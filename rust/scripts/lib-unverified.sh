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

# screen_is_locked [ioreg 输出]：登录会话屏幕是否锁定（`ioreg -n Root -d1 -a` 里 CGSSessionScreenIsLocked 为 true）。
# 不给参数时实时读取 ioreg；给参数时解析该文本（自测用）。锁定返回 0，否则返回 1。
screen_is_locked() {
  local text=${1-$(ioreg -n Root -d1 -a 2>/dev/null)}
  local rest=${text#*CGSSessionScreenIsLocked}
  [[ "$rest" != "$text" && "${rest[1,40]}" == *"<true/>"* ]]
}

# screen_lock_notice [ioreg 输出]：屏幕锁定时向标准错误醒目提示先解锁（任务单 15）；未锁定时不输出。
# 只提示，不改变“存在未验证项即不通过”的规则。总是返回 0。
screen_lock_notice() {
  screen_is_locked "$@" || return 0
  print -u2 "\n!!! 屏幕已锁定：依赖 key 窗口的 e2e 断言会降级为未验证项，本次验收将判为不通过。"
  print -u2 "!!! 请先解锁屏幕再运行；已知环境下确需放行时设 AARS_ALLOW_UNVERIFIED=1（仍会列出未验证项）。"
  return 0
}

# reject_dev_switches：只供开发的开关（环境变量名以 AARS_E2E 开头：AARS_E2E、AARS_E2E_ONLY、AARS_E2E_ASSUME_LOCKED、
# AARS_E2E_SIMULATE_UNVERIFIED 等）会改变构建产物或 e2e 的执行范围与判定，不得影响验收（任务单 18）。
# 当前环境里存在任何这类已导出的变量时，向标准错误醒目列出并返回 1；没有时不输出、返回 0。
# 放行开关 AARS_ALLOW_UNVERIFIED 不在此列（它的效果在结尾醒目列出，见 unverified_verdict）。
reject_dev_switches() {
  local name found=()
  for name in ${(k)parameters[(I)AARS_E2E*]}; do
    [[ ${parameters[$name]} == *export* ]] && found+=("$name=${(P)name}")
  done
  (( ${#found} )) || return 0
  print -u2 "\n!!! 验收不通过：环境里设置了只供开发的开关，它们会改变 e2e 的执行范围或判定："
  for name in $found; do print -u2 "  [开发开关] $name"; done
  print -u2 "请在干净的环境里运行（例如先 unset ${(j: :)${found%%=*}}）。"
  return 1
}
