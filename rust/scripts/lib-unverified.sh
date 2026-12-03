# 未验证项（环境降级）的收集与判定，被 accept.sh 和 test-unverified-rule.sh 引用（复审3-2）。
#
# 约定：e2e 把每个未验证 / 降级项打印为一行，固定前缀 `AARS-E2E-UNVERIFIED: <项>｜<原因>`。
# 规则：存在任何未验证项时验收默认不通过；设 AARS_ALLOW_UNVERIFIED=1 才放行（已知环境下），
#       放行时仍在结尾醒目列出。
UNVERIFIED_PREFIX="AARS-E2E-UNVERIFIED: "
typeset -ga UNVERIFIED

# collect_unverified <某段输出>：把其中的未验证行追加进全局数组 UNVERIFIED。
collect_unverified() {
  local line
  for line in "${(@f)1}"; do
    [[ "$line" == ${UNVERIFIED_PREFIX}* ]] && UNVERIFIED+=("${line#$UNVERIFIED_PREFIX}")
  done
  return 0
}

# unverified_verdict：打印未验证清单并判定。无未验证项返回 0；有且未加开关返回 1；有且加了开关返回 0。
unverified_verdict() {
  (( ${#UNVERIFIED} )) || return 0
  local item
  if [[ "${AARS_ALLOW_UNVERIFIED:-}" == 1 ]]; then
    print -u2 "\n!!! 未验证项 ${#UNVERIFIED} 个（已用 AARS_ALLOW_UNVERIFIED=1 放行，以下内容没有被真实验证）："
    for item in $UNVERIFIED; do print -u2 "  [未验证·放行] $item"; done
    return 0
  fi
  print -u2 "\n!!! 验收不通过：存在 ${#UNVERIFIED} 个未验证项（环境降级，断言没有真实执行）："
  for item in $UNVERIFIED; do print -u2 "  [未验证] $item"; done
  print -u2 "已知环境下确需放行时设 AARS_ALLOW_UNVERIFIED=1（仍会列出）。"
  return 1
}
