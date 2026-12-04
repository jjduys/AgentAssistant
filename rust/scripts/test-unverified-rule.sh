#!/bin/zsh
# 自测：验收脚本对“未验证项”的判定规则（复审3-2）。
#   1) 输出里没有未验证行 -> 通过；
#   2) 有一个降级项（固定前缀行）-> 默认判为不通过，并在清单里列出；
#   3) 同样的输出加 AARS_ALLOW_UNVERIFIED=1 -> 放行，仍醒目列出；
#   4) 锁屏检测：锁定时醒目提示先解锁，未锁定时不提示，且不改变以上规则（任务单 15）；
#   5) 只供开发的开关（AARS_E2E、AARS_E2E_ONLY、AARS_E2E_ASSUME_LOCKED 等 AARS_E2E* 环境变量）
#      出现在验收环境里即判失败，accept.sh 在任何检查之前执行这条规则（任务单 18）。
# 用法：zsh rust/scripts/test-unverified-rule.sh
set -uo pipefail
HERE="${0:A:h}"
source "$HERE/lib-unverified.sh"

failed=0
check() { # 名称 期望退出码 实际退出码
  if [[ $2 == $3 ]]; then print "  ok   $1"; else print -u2 "  FAIL $1：期望退出码 $2，实际 $3"; failed=1; fi
}

clean=$'e2e: 骨架 ... ok\nAgentAssistantRS e2e: PASS'
degraded=$'e2e: 骨架 ... ok\nAARS-E2E-UNVERIFIED: 模拟降级项｜屏幕已锁定\nAgentAssistantRS e2e: PASS'

( unset AARS_ALLOW_UNVERIFIED; UNVERIFIED=(); collect_unverified "$clean"; unverified_verdict >/dev/null 2>&1 ); check "无未验证项时通过" 0 $?

( unset AARS_ALLOW_UNVERIFIED; UNVERIFIED=(); collect_unverified "$degraded"; unverified_verdict >/dev/null 2>&1 ); check "有降级项默认不通过" 1 $?

report=$( unset AARS_ALLOW_UNVERIFIED; UNVERIFIED=(); collect_unverified "$degraded"; unverified_verdict 2>&1 )
[[ "$report" == *"模拟降级项｜屏幕已锁定"* ]] && print "  ok   不通过时列出降级项" || { print -u2 "  FAIL 不通过时应列出降级项：$report"; failed=1; }

( AARS_ALLOW_UNVERIFIED=1; UNVERIFIED=(); collect_unverified "$degraded"; unverified_verdict >/dev/null 2>&1 ); check "加开关放行" 0 $?

report=$( AARS_ALLOW_UNVERIFIED=1; UNVERIFIED=(); collect_unverified "$degraded"; unverified_verdict 2>&1 )
[[ "$report" == *"模拟降级项｜屏幕已锁定"* && "$report" == *"AARS_ALLOW_UNVERIFIED"* ]] && print "  ok   放行时仍醒目列出" || { print -u2 "  FAIL 放行时应列出降级项：$report"; failed=1; }

# 锁屏检测（任务单 15）：accept.sh 开始时检测屏幕是否锁定，锁定时醒目提示先解锁；不改变上面的判定规则。
locked_ioreg=$'<dict>\n\t<key>CGSSessionScreenIsLocked</key>\n\t<true/>\n</dict>'
unlocked_ioreg=$'<dict>\n\t<key>CGSSessionOnConsoleKey</key>\n\t<true/>\n</dict>'
( screen_is_locked "$locked_ioreg" ); check "锁屏输出判为锁定" 0 $?
( screen_is_locked "$unlocked_ioreg" ); check "未锁屏输出判为未锁定" 1 $?
notice=$( screen_lock_notice "$locked_ioreg" 2>&1 )
[[ "$notice" == *"屏幕已锁定"* && "$notice" == *"解锁"* ]] && print "  ok   锁屏时醒目提示先解锁" || { print -u2 "  FAIL 锁屏时应提示先解锁：$notice"; failed=1; }
notice=$( screen_lock_notice "$unlocked_ioreg" 2>&1 )
[[ -z "$notice" ]] && print "  ok   未锁屏时不提示" || { print -u2 "  FAIL 未锁屏时不应提示：$notice"; failed=1; }
( unset AARS_ALLOW_UNVERIFIED; UNVERIFIED=(); screen_lock_notice "$locked_ioreg" >/dev/null 2>&1; collect_unverified "$degraded"; unverified_verdict >/dev/null 2>&1 ); check "锁屏提示不改变判定规则" 1 $?

# 只供开发的开关（任务单 18）：验收环境里出现任何 AARS_E2E* 环境变量即判失败，并醒目列出。
( unset -m 'AARS_E2E*'; reject_dev_switches >/dev/null 2>&1 ); check "没有开发开关时放行" 0 $?
( unset -m 'AARS_E2E*'; export AARS_ALLOW_UNVERIFIED=1; reject_dev_switches >/dev/null 2>&1 ); check "放行开关 AARS_ALLOW_UNVERIFIED 不算开发开关" 0 $?
for var in AARS_E2E_ONLY AARS_E2E_ASSUME_LOCKED AARS_E2E_SIMULATE_UNVERIFIED AARS_E2E; do
  ( unset -m 'AARS_E2E*'; export $var=1; reject_dev_switches >/dev/null 2>&1 ); check "设置 $var 时判失败" 1 $?
done
report=$( unset -m 'AARS_E2E*'; export AARS_E2E_ONLY=骨架; reject_dev_switches 2>&1 )
[[ "$report" == *"AARS_E2E_ONLY"* ]] && print "  ok   判失败时列出开关名" || { print -u2 "  FAIL 判失败时应列出开关名：$report"; failed=1; }
# accept.sh 必须在第一个检查之前执行这条规则；满足时再真实运行一次（带开关应立即失败，且不进入任何检查）。
accept="$HERE/accept.sh"
guard_line=$(grep -n '^reject_dev_switches' "$accept" | head -1 | cut -d: -f1)
first_step=$(grep -n '^step ' "$accept" | head -1 | cut -d: -f1)
if [[ -n "$guard_line" && -n "$first_step" ]] && (( guard_line < first_step )); then
  print "  ok   accept.sh 在第一个检查之前拒绝开发开关"
  out=$( unset -m 'AARS_E2E*'; export AARS_E2E_ONLY=骨架; perl -e 'alarm shift; exec @ARGV' 20 zsh "$accept" 2>&1 ); code=$?
  [[ $code -ne 0 && "$out" == *"AARS_E2E_ONLY"* && "$out" != *"==> "* ]] && print "  ok   带 AARS_E2E_ONLY 运行 accept.sh 立即判失败" || { print -u2 "  FAIL 带 AARS_E2E_ONLY 运行 accept.sh 应立即判失败（退出码 $code）：$out"; failed=1; }
else
  print -u2 "  FAIL accept.sh 应在第一个检查之前调用 reject_dev_switches"; failed=1
fi

exit $failed
