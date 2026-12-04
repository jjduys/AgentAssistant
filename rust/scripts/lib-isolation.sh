# 验收中运行正式二进制时的隔离（任务单 15）：被 accept.sh 与 check-release-no-e2e.sh 引用。
#
# 背景：正式包的 bundle id 是 local.agentassistant.rs，与主人正在使用的正式版相同；直接启动正式包会读写
# 正式版偏好域（~/Library/Preferences/local.agentassistant.rs.plist），且按默认设置注册 ⌃⌥Space、⌃⌥Return、⌃⌥V。
# 所以验收里凡是要启动正式二进制的检查，一律：
#   1) 用正式包的副本，副本 bundle id 改为 local.agentassistant.rs.smoke（二进制不变，只换偏好域）；
#   2) 数据根里预置 settings.json，三个快捷键都是测试专用组合 ⌃⌥⌘F13/F14/F15，不注册任何真实组合。
SMOKE_BUNDLE_ID=local.agentassistant.rs.smoke

# isolated_release_copy <正式 .app> <目标目录>：把正式包复制到目标目录，改 bundle id 为 SMOKE_BUNDLE_ID 并 ad-hoc 重签。
# 输出（标准输出）：副本里的可执行文件路径。失败返回非零。
isolated_release_copy() {
  local app=$1 dir=$2
  local copy="$dir/${app:t}"
  cp -R "$app" "$copy" || return 1
  /usr/bin/plutil -replace CFBundleIdentifier -string $SMOKE_BUNDLE_ID "$copy/Contents/Info.plist" || return 1
  codesign --force --sign - "$copy" >/dev/null 2>&1 || return 1
  [[ $(/usr/bin/plutil -extract CFBundleIdentifier raw "$copy/Contents/Info.plist") == $SMOKE_BUNDLE_ID ]] || return 1
  print -r -- "$copy/Contents/MacOS/AgentAssistantRS"
}

# seed_test_hotkeys <数据根>：写入只含测试专用快捷键的 settings.json（⌃⌥⌘F13 / ⌃⌥⌘F14 / ⌃⌥⌘F15，修饰位 6400）。
seed_test_hotkeys() {
  print -r -- '{"shelfShortcut":{"keyCode":105,"modifiers":6400,"keyLabel":"F13"},"latestShortcut":{"keyCode":107,"modifiers":6400,"keyLabel":"F14"},"triggerCorner":"topLeft","clipboardShortcut":{"keyCode":113,"modifiers":6400,"keyLabel":"F15"},"recordsClipboard":false,"clipboardRetentionDays":3}' > "$1/settings.json"
}

# cleanup_test_domains：删除 e2e 与冒烟副本的偏好域（只删这两个测试域，绝不碰正式版 local.agentassistant.rs）。
# `defaults delete` 之后 cfprefsd 会写回一个内容为空字典的 plist（任务单 17），所以再删掉这两个文件本身；
# 删除前先经 cfprefsd 清空，文件删掉后它不会再写回（没有进程再写这两个域）。
cleanup_test_domains() {
  local id
  for id in local.agentassistant.rs.e2e $SMOKE_BUNDLE_ID; do
    defaults delete $id >/dev/null 2>&1
    rm -f "$HOME/Library/Preferences/$id.plist"
  done
  return 0
}

# test_domain_files：列出（标准输出）e2e 与冒烟副本偏好域在 ~/Library/Preferences 下的残留文件（只看这两个测试域）。
test_domain_files() {
  local id f
  for id in local.agentassistant.rs.e2e $SMOKE_BUNDLE_ID; do
    f="$HOME/Library/Preferences/$id.plist"
    [[ -e "$f" ]] && print -r -- "$f"
  done
  return 0
}

# check_test_domains_clean：清理测试偏好域后不得留下任何文件（含 cfprefsd 写回的空 plist，任务单 17）。
check_test_domains_clean() {
  cleanup_test_domains
  local left; left=$(test_domain_files)
  [[ -z "$left" ]] || { print -u2 "测试偏好域清理后仍有残留文件：\n$left"; return 1; }
}
