#!/bin/zsh
# 验收脚本：一条命令跑完全部检查，任一步失败即停止并以非零退出。
# 用法：zsh rust/scripts/accept.sh
#
# 加检查：在“检查清单”里追加一行 `step "<名称>" <命令…>`；复杂检查写成本文件里的函数再 step 调用。
# 约束：所有运行期检查都用隔离数据根（临时目录），绝不读写真实数据目录。
set -uo pipefail
RUST_DIR="${0:A:h:h}"
cd "$RUST_DIR"
# 非登录 shell 下沿用登录 shell 的 PATH 以找到 Rust 工具链
(( $+commands[cargo] )) || export PATH="$(zsh -lc 'print -r -- $PATH')"
APP="$RUST_DIR/build/AgentAssistant2.app"
BIN="$APP/Contents/MacOS/AgentAssistantRS"
# e2e 测试包：带 `e2e` feature 的单独构建，只用来跑 --e2e；正式 .app 不含 e2e 入口。
E2E_BIN="$RUST_DIR/build/AgentAssistant2-e2e.app/Contents/MacOS/AgentAssistantRS"
CORE=agentassistant-core
PASSED=()
# 未验证项（环境降级）规则：存在即默认不通过，AARS_ALLOW_UNVERIFIED=1 放行（见 lib-unverified.sh）。
source "$RUST_DIR/scripts/lib-unverified.sh"
# 正式二进制的隔离运行（独立偏好域 + 测试专用快捷键）与测试偏好域清理，见 lib-isolation.sh。
source "$RUST_DIR/scripts/lib-isolation.sh"
# 只供开发的开关（AARS_E2E* 环境变量）不得影响验收：检测到即判失败，在任何检查之前（任务单 18）。
reject_dev_switches || exit 1
# 结束（含失败退出）时清理 e2e 与冒烟副本的偏好域残留，并删除正式包副本。
SMOKE_DIR=$(mktemp -d "${TMPDIR:-/tmp}/aars-release-copy.XXXXXX")
trap 'cleanup_test_domains; rm -rf "$SMOKE_DIR"' EXIT
# 开始前检测屏幕是否锁定：锁定时醒目提示先解锁（不改变“存在未验证项即不通过”的规则）。
screen_lock_notice

step() {
  local name=$1; shift
  print "\n==> $name"
  local started=$SECONDS
  if "$@"; then
    PASSED+=("$name（$((SECONDS - started))s）")
  else
    print -u2 "\n验收失败：$name"
    unverified_verdict   # 失败时也列出此前已收集的未验证项（仅供参考）
    exit 1
  fi
}

# —— 复合检查 ——

plist_checks() {
  local plist="$APP/Contents/Info.plist"
  plutil -lint "$plist" || return 1
  [[ $(plutil -extract CFBundleIdentifier raw "$plist") == local.agentassistant.rs ]] || { print -u2 "CFBundleIdentifier 不符"; return 1; }
  [[ $(plutil -extract LSUIElement raw "$plist") == true ]] || { print -u2 "LSUIElement 不为 true"; return 1; }
  [[ $(plutil -extract CFBundleDocumentTypes.0.CFBundleTypeExtensions.5 raw "$plist") == csv ]] || { print -u2 "未声明文档类型（用此应用打开）"; return 1; }
  [[ $(plutil -extract LSMinimumSystemVersion raw "$plist") == 13.0 ]] || { print -u2 "最低系统版本不是 13.0"; return 1; }
}

# e2e 测试包的 bundle id 必须是独立的 e2e 域（复审3-1）。
e2e_plist_check() {
  local plist="$RUST_DIR/build/AgentAssistant2-e2e.app/Contents/Info.plist"
  [[ $(plutil -extract CFBundleIdentifier raw "$plist") == local.agentassistant.rs.e2e ]] || { print -u2 "e2e 包 CFBundleIdentifier 不是 local.agentassistant.rs.e2e"; return 1; }
}

run_e2e() {
  local out
  # 每次运行前清空 e2e 自己的偏好域（只清 .e2e 域，绝不碰正式版 local.agentassistant.rs）。
  defaults delete local.agentassistant.rs.e2e 2>/dev/null
  # perl alarm 作外部时限（macOS 自带，不依赖 coreutils timeout）；程序内另有 150 秒看门狗。
  out=$(perl -e 'alarm shift; exec @ARGV' 180 "$E2E_BIN" --e2e 2>&1); local code=$?
  print -r -- "$out"
  collect_unverified "$out"
  [[ $code -eq 0 && "$out" == *"AgentAssistantRS e2e: PASS"* ]]
}

# 经右键菜单真实退出：同样收集其输出里的未验证项。
run_e2e_quit() {
  local out
  out=$(zsh scripts/e2e-quit.sh "$E2E_BIN" 2>&1); local code=$?
  print -r -- "$out"
  collect_unverified "$out"
  return $code
}

# 正式包的隔离副本（bundle id local.agentassistant.rs.smoke），供下面两个要启动正式二进制的检查使用。
make_release_copy() {
  RELEASE_COPY_BIN=$(isolated_release_copy "$APP" "$SMOKE_DIR") && [[ -x "$RELEASE_COPY_BIN" ]]
}

# 以隔离数据根真实启动正式二进制（隔离副本，测试专用快捷键）：进程存活且生成存储目录后，发 SIGTERM 结束（最长 10 秒）。
launch_smoke() {
  local root; root=$(mktemp -d "${TMPDIR:-/tmp}/aars-smoke.XXXXXX")
  seed_test_hotkeys "$root"
  AGENTASSISTANT_RS_HOME="$root/env-should-lose" "$RELEASE_COPY_BIN" --data-dir "$root" &
  local pid=$! ok=1
  for _ in {1..50}; do
    if [[ -d "$root/Files" ]]; then ok=0; break; fi
    sleep 0.2
  done
  sleep 1
  if ! kill -0 $pid 2>/dev/null; then print -u2 "进程已提前退出"; ok=1; fi
  kill $pid 2>/dev/null; wait $pid 2>/dev/null
  [[ ! -e "$root/env-should-lose" ]] || { print -u2 "--data-dir 未优先于环境变量"; ok=1; }
  rm -rf "$root"
  return $ok
}

# 正式二进制（隔离副本）带 --trace-input 启动：日志只写到给定文件，且有表头与首次轮询状态行；最长 10 秒后结束。
trace_smoke() {
  local root; root=$(mktemp -d "${TMPDIR:-/tmp}/aars-trace.XXXXXX")
  seed_test_hotkeys "$root"
  local log="$root/trace.log"
  "$RELEASE_COPY_BIN" --data-dir "$root" --trace-input "$log" &
  local pid=$! ok=1
  for _ in {1..50}; do
    if grep -q " start " "$log" 2>/dev/null && grep -q " poll " "$log" 2>/dev/null; then ok=0; break; fi
    sleep 0.2
  done
  kill $pid 2>/dev/null; wait $pid 2>/dev/null
  (( ok == 0 )) || { print -u2 "追踪日志缺少表头或轮询行："; cat "$log" 2>/dev/null >&2; }
  rm -rf "$root"
  return $ok
}

# —— 检查清单（按顺序执行）——
step "未验证项规则自测"             zsh scripts/test-unverified-rule.sh
step "cargo fmt --check"            cargo fmt --all --check
step "cargo clippy -D warnings（含 e2e）" cargo clippy --workspace --all-targets --all-features -- -D warnings
step "cargo clippy -D warnings（正式构建）" cargo clippy --workspace --all-targets -- -D warnings
step "cargo test"                   cargo test --workspace --all-features
step "核心 check: Windows"          cargo check -p $CORE --all-features --target x86_64-pc-windows-gnu
step "核心 check: Linux"            cargo check -p $CORE --all-features --target x86_64-unknown-linux-gnu
step "构建 .app"                    zsh scripts/build-app.sh
step "codesign --verify"            codesign --verify --strict --verbose=2 "$APP"
step "Info.plist 校验"              plist_checks
step "构建 e2e 测试包"              env AARS_E2E=1 zsh scripts/build-app.sh
step "e2e 包使用独立 bundle id"     e2e_plist_check
step "正式包隔离副本（独立偏好域）" make_release_copy
step "正式包不含 e2e"               zsh scripts/check-release-no-e2e.sh "$RELEASE_COPY_BIN"
step "e2e"                          run_e2e
step "e2e：经右键菜单真实退出"     run_e2e_quit
step "隔离数据根启动冒烟"           launch_smoke
step "正式包输入追踪（--trace-input）" trace_smoke
step "测试偏好域运行后不留文件"     check_test_domains_clean

print "\n各项检查："
for p in $PASSED; do print "  [通过] $p"; done
# 未验证项：默认判不通过；AARS_ALLOW_UNVERIFIED=1 放行但醒目列出。
if unverified_verdict; then
  print "\n验收通过$([[ ${#UNVERIFIED} -gt 0 ]] && print '（含已放行的未验证项，见上）')。"
else
  exit 1
fi
