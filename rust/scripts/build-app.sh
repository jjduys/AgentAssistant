#!/bin/zsh
# 构建 AgentAssistantRS.app：release 构建 → 拼装包结构 → 写 Info.plist → ad-hoc 签名。
# 用法：zsh rust/scripts/build-app.sh            产物：rust/build/AgentAssistantRS.app
# 环境变量：AARS_BUILD_NUMBER 覆盖构建号（默认 1）。
set -euo pipefail
RUST_DIR="${0:A:h:h}"
cd "$RUST_DIR"
# 非登录 shell 下沿用登录 shell 的 PATH 以找到 Rust 工具链
(( $+commands[cargo] )) || export PATH="$(zsh -lc 'print -r -- $PATH')"

VERSION=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version *= *"\(.*\)"/\1/p' Cargo.toml)
BUILD="${AARS_BUILD_NUMBER:-1}"
[[ -n "$VERSION" ]] || { print -u2 "无法从 Cargo.toml 读取版本号"; exit 1; }

export MACOSX_DEPLOYMENT_TARGET=13.0
cargo build --release -p agentassistant-macos

APP="$RUST_DIR/build/AgentAssistantRS.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/AgentAssistantRS "$APP/Contents/MacOS/AgentAssistantRS"
sed -e "s/__VERSION__/$VERSION/" -e "s/__BUILD__/$BUILD/" resources/Info.plist > "$APP/Contents/Info.plist"
cp resources/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"
codesign --force --sign - "$APP"
print "Built: $APP（版本 $VERSION，构建号 $BUILD）"
