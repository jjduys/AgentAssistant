#!/bin/zsh
# 正式构建不含 e2e 检查（审查 M4）：给定正式二进制，验证
#   1) 带 --e2e 启动不进入 e2e、不删除隔离目录里的哨兵文件；
#   2) 二进制里没有 e2e 入口标志与核心 testing 替身的符号/字符串。
# 用法：zsh rust/scripts/check-release-no-e2e.sh <二进制路径>
# 只用隔离临时目录，绝不碰真实数据目录；被检查的进程最多存活 8 秒。
# 传入的二进制应来自 lib-isolation.sh 的隔离副本（独立 bundle id）；数据根里预置测试专用快捷键，不注册真实组合。
set -uo pipefail
BIN="${1:?用法：check-release-no-e2e.sh <二进制路径>}"
source "${0:A:h}/lib-isolation.sh"
[[ -x "$BIN" ]] || { print -u2 "找不到可执行文件：$BIN"; exit 1; }

root=$(mktemp -d "${TMPDIR:-/tmp}/aars-noe2e.XXXXXX")
mkdir -p "$root/Files"
print keep > "$root/Files/sentinel.txt"
print keep > "$root/sentinel-root.txt"
seed_test_hotkeys "$root"
out="$root/out.log"
failed=0

# 带 --e2e 与隔离数据根启动，8 秒后结束进程（正式构建应按普通模式常驻，e2e 则会在几秒内跑完并清理文件）。
"$BIN" --e2e --data-dir "$root" > "$out" 2>&1 &
pid=$!
sleep 8
alive=0; kill -0 $pid 2>/dev/null && alive=1
kill $pid 2>/dev/null; wait $pid 2>/dev/null

if grep -q "AgentAssistantRS e2e" "$out"; then
  print -u2 "失败：正式构建带 --e2e 启动进入了 e2e"; failed=1
fi
if [[ $alive -ne 1 ]]; then
  print -u2 "失败：正式构建带 --e2e 启动后没有按普通模式常驻（进程提前退出）"; failed=1
fi
for f in "$root/Files/sentinel.txt" "$root/sentinel-root.txt"; do
  [[ -e "$f" ]] || { print -u2 "失败：哨兵文件被删除：${f:t}"; failed=1; }
done

# 二进制里不应有 e2e 入口标志、e2e 输出文案与核心 testing 替身类型名。
hits=$(LC_ALL=C strings - "$BIN" | grep -E -- '--e2e|AgentAssistantRS e2e|MemoryPmset|MemoryTrash|FakeHotkeyProbe|ControlledClock|e2e_ports|park_pointer_for_e2e' | LC_ALL=C sort -u | head -8)
if [[ -n "$hits" ]]; then
  print -u2 "失败：二进制里含 e2e / testing 痕迹："; print -u2 -r -- "$hits"; failed=1
fi

rm -rf "$root"
(( failed == 0 )) && print "正式构建不含 e2e：通过"
exit $failed
