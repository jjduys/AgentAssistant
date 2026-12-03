#!/bin/zsh
# 构建 AgentAssistant2.app：release 构建 → 拼装包结构 → 写 Info.plist → ad-hoc 签名。
# 用法：zsh rust/scripts/build-app.sh            产物：rust/build/AgentAssistant2.app
# 环境变量：AARS_BUILD_NUMBER 覆盖构建号（默认 1）。
#           AARS_E2E=1 构建带 `e2e` feature 的测试包（独立 target 目录，产物 rust/build/AgentAssistant2-e2e.app），
#           只供验收脚本跑 --e2e，且 bundle id 为 local.agentassistant.rs.e2e（不碰正式版偏好域）；正式包（默认）绝不带 e2e 入口。
set -euo pipefail
RUST_DIR="${0:A:h:h}"
cd "$RUST_DIR"
# 非登录 shell 下沿用登录 shell 的 PATH 以找到 Rust 工具链
(( $+commands[cargo] )) || export PATH="$(zsh -lc 'print -r -- $PATH')"

VERSION=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version *= *"\(.*\)"/\1/p' Cargo.toml)
BUILD="${AARS_BUILD_NUMBER:-1}"
[[ -n "$VERSION" ]] || { print -u2 "无法从 Cargo.toml 读取版本号"; exit 1; }

export MACOSX_DEPLOYMENT_TARGET=13.0
if [[ "${AARS_E2E:-}" == 1 ]]; then
  OUT_NAME="AgentAssistant2-e2e.app"
  TARGET_DIR="$RUST_DIR/target/e2e"
  CARGO_TARGET_DIR="$TARGET_DIR" cargo build --release -p agentassistant-macos --features e2e
else
  OUT_NAME="AgentAssistant2.app"
  TARGET_DIR="$RUST_DIR/target"
  cargo build --release -p agentassistant-macos
fi

APP="$RUST_DIR/build/$OUT_NAME"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$TARGET_DIR/release/AgentAssistantRS" "$APP/Contents/MacOS/AgentAssistantRS"
sed -e "s/__VERSION__/$VERSION/" -e "s/__BUILD__/$BUILD/" resources/Info.plist > "$APP/Contents/Info.plist"
if [[ "${AARS_E2E:-}" == 1 ]]; then
  # e2e 测试包用独立 bundle id，与正式版（local.agentassistant.rs）的偏好域彻底分开。
  /usr/bin/plutil -replace CFBundleIdentifier -string local.agentassistant.rs.e2e "$APP/Contents/Info.plist"
fi
cp resources/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"
codesign --force --sign - "$APP"
print "Built: $APP（版本 $VERSION，构建号 $BUILD）"
