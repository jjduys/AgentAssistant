#!/bin/zsh
# 经右键菜单真实退出（审查 N1）：在子进程层面判定应用按时真正退出。
#   进程内（--e2e-quit）：打开编辑窗口留下未保存改动，对“退出 AgentAssistant”的原生菜单项执行动作；
#   本脚本判定：退出码 0、总耗时不超过上限、出现“触发”与“将要退出”两行标记、没有 FAIL、
#   未保存的改动已落盘（退出保护在真实退出路径上执行了强制保存）。
# 用法：zsh rust/scripts/e2e-quit.sh <e2e 二进制路径>
# 只用隔离临时目录（脚本创建并删除）；外部时限 30 秒，进程内另有 20 秒看门狗。
set -uo pipefail
zmodload zsh/datetime   # EPOCHREALTIME
BIN="${1:?用法：e2e-quit.sh <e2e 二进制路径>}"
[[ -x "$BIN" ]] || { print -u2 "找不到可执行文件：$BIN"; exit 1; }
LIMIT=15   # 启动、布置与退出的总耗时上限（秒）；正常约 2 秒

root=$(mktemp -d "${TMPDIR:-/tmp}/aars-e2e-quit.XXXXXX")
started=$EPOCHREALTIME
out=$(perl -e 'alarm shift; exec @ARGV' 30 "$BIN" --e2e-quit --data-dir "$root" 2>&1); code=$?
elapsed=$(( EPOCHREALTIME - started ))
print -r -- "$out"
printf "e2e-quit: 退出码 %d，用时 %.1f 秒\n" $code $elapsed

failed=0
fail() { print -u2 "失败：$1"; failed=1; }
(( code == 0 )) || fail "进程应由 AppKit 真实退出（退出码 0），实际退出码 $code"
(( elapsed <= LIMIT )) || fail "应在 $LIMIT 秒内退出，实际 $(printf %.1f $elapsed) 秒"
[[ "$out" == *"e2e-quit: 触发右键菜单项“退出 AgentAssistant”"* ]] || fail "没有触发退出菜单项"
[[ "$out" == *"e2e-quit: 收到 NSApplicationWillTerminateNotification"* ]] || fail "AppKit 没有发出“将要退出”通知"
[[ "$out" != *"FAIL"* ]] || fail "进程报告失败"
saved=$(<"$root/Files/menu-quit.txt" 2>/dev/null)
[[ "$saved" == "经菜单退出前的改动" ]] || fail "退出前的未保存改动应已落盘，实际：${saved:-<无>}"

rm -rf "$root"
exit $failed
