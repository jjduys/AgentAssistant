#!/bin/zsh
# 开发时按功能只跑相关 e2e 场景（不是验收：accept.sh 检测到 AARS_E2E_ONLY 会判失败）。
# 用法：zsh scripts/e2e-feature.sh <功能> [--no-build]      无参数或未知功能：列出全部功能
# 全量 e2e 只在一批功能全部完成后由 accept.sh 跑一次。功能到场景的映射依据 docs 与分析报告，场景名片段见 e2e/mod.rs。
set -uo pipefail
RUST_DIR="${0:A:h:h}"; cd "$RUST_DIR"
typeset -A F
F[shelf]='骨架|组字时展开吊栏|吊栏收起后|焦点在其他应用'      # 吊栏展开/收起/键盘焦点
F[paste]='添加文件|骨架'                                      # ⌘V、拖入、导入、新建、＋菜单
F[trigger]='触发角|拖入离开|右键菜单打开期间'                  # 触发角、自动收起
F[cards]='吊栏卡片'                                           # 卡片外观、折叠、刷新
F[open]='单击吊栏卡片|单击卡片打开|⌃⌥Return|打开编辑'         # 卡片点击、批量打开、编辑窗口
F[access]='系统自动选中|编辑窗口内只认'                       # 标签访问记录
F[ime]='中文输入法组字|经吊栏卡片打开后真实|输入诊断'          # 输入法（依赖真实输入源）
F[clipboard]='剪贴板历史|模态期间'
F[reading]="阅读视图"
F[settings]='设置窗口|设置保存'
F[screenshot]='截图接收'
F[sleep]='永不睡眠'
F[menu]='菜单、关于|骨架'
name=${1:-}; [[ -n ${F[$name]:-} ]] || { print "用法：$0 <功能> [--no-build]\n可选功能："; for k in ${(ko)F}; do print "  $k\t${F[$k]}"; done; exit 2; }
[[ ${2:-} == --no-build ]] || AARS_E2E=1 zsh scripts/build-app.sh >/dev/null || exit 1
defaults delete local.agentassistant.rs.e2e 2>/dev/null
AARS_E2E_ONLY=${F[$name]} perl -e 'alarm shift; exec @ARGV' 180 build/AgentAssistant2-e2e.app/Contents/MacOS/AgentAssistantRS --e2e 2>&1 | grep -E '^(e2e:|AgentAssistantRS e2e)'
code=${pipestatus[1]}
defaults delete local.agentassistant.rs.e2e 2>/dev/null; rm -f ~/Library/Preferences/local.agentassistant.rs.e2e.plist
exit $code
