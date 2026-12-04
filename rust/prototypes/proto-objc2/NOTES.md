# proto-objc2 NOTES（PROTOTYPE，用完即弃）

## 版本（docs 经 context7 核对）
objc2 0.6.5 / objc2-foundation 0.3.2 / objc2-app-kit 0.3.2 / tray-icon 0.27.0 / global-hotkey 0.10.0；Rust 1.100.1，macOS arm64。

## 度量
- 代码行数：245（src/main.rs，单文件）
- `unsafe` 出现次数：14（含 `#[unsafe(method)]`/`#[unsafe(super)]` 属性与 define_class! 内的 unsafe impl；真正手写 unsafe 块约 3 处）
- 直接依赖数：5（传递依赖共约 95 个 crate）
- `cargo build --release` 冷构建（先 cargo clean）：28 s
- 二进制体积：1098352 字节（约 1.05 MiB）

## 验收结果
- `--self-check` 退出码 0；out/state.json：panel_visible=true、hides_on_deactivate=false、app_is_active=false、panel_level=25、collection_behavior=273（CanJoinAllSpaces|Stationary|FullScreenAuxiliary）。

## 事件接入方式
NSApplication.run() 主循环 + 一个 0.1s 重复 NSTimer（target 为 define_class! 的 Delegate），在主线程轮询 GlobalHotKeyEvent / TrayIconEvent / MenuEvent 三个 receiver。快捷键最多 100ms 延迟。

## 坑与绕过
- `ivars()` 需要 import `DefinedClass`；define_class! 里 ivars 用 `#[ivars = T]` + `alloc().set_ivars()` 再 `msg_send![super(..), initWithFrame:]`。
- tray-icon 要左键切换面板：`with_menu_on_left_click(false)`，改在 `TrayIconEvent::Click{Left,Up}` 切换；右键弹菜单由其默认处理。
- 非激活面板：Borderless | NonactivatingPanel + `orderFrontRegardless`（不用 makeKeyAndOrderFront）；`setHidesOnDeactivate(false)`。拖出需 `acceptsFirstMouse` 返回 true。
- 面板级别用常量 25（NSStatusWindowLevel）手写，未使用符号常量。
- JSON 手拼（不引入 serde_json），仅转义 `"` 与 `\`。

## 做不到 / 未验证
- 未实机验证：左键/右键点击托盘、实际按下 ⌃⌥Space、真实拖到访达（无人值守无法操作）；拖放仅编译通过+代码路径符合 NSDraggingSource/NSURL 复制语义。
- 未验证“浮在其他应用的全屏空间之上”（需手工测；level 25 + FullScreenAuxiliary 理论可行）。
- HOTKEY_CONFLICT 仅在 register 返回错误时打印，未构造冲突场景测试。
- 无 .app bundle：以裸二进制运行，Accessory 策略由代码设置，不依赖 Info.plist LSUIElement。
