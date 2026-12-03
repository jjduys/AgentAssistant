#!/bin/zsh
# 自测：验收脚本对“未验证项”的判定规则（复审3-2）。
#   1) 输出里没有未验证行 -> 通过；
#   2) 有一个降级项（固定前缀行）-> 默认判为不通过，并在清单里列出；
#   3) 同样的输出加 AARS_ALLOW_UNVERIFIED=1 -> 放行，仍醒目列出。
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

exit $failed
