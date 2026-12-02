# proto-ferrokit 笔记（一次性原型）

## 依赖版本
- ferrokit 0.15.2（crates.io 已发布，`=0.15.2` 锁定）；cargo-ferrokit 0.15.2（`cargo install` 装入 ~/.cargo/bin）
- global-hotkey 0.7.0、objc2 0.6.5、objc2-app-kit 0.3.2、objc2-foundation 0.3.2
- 查证：context7（/lhassa8/ferrokit、/tauri-apps/global-hotkey、/websites/rs_objc2-app-kit）+ ferrokit 仓库 AGENTS.md / API.md

## 度量
| 项 | 值 |
|---|---|
| 代码行数 | src/main.rs 254 行 |
| `unsafe` 出现次数 | grep 10 处：真实 unsafe 块/impl 6 处 + `#[unsafe(...)]` 宏属性 4 处 |
| 直接依赖数 | 5（ferrokit、global-hotkey、objc2、objc2-foundation、objc2-app-kit）；Cargo.lock 共 64 个包（含自身） |
| 冷构建（先 cargo clean） | `cargo build --release` 22.8 s（real；user 62.9 s） |
| 二进制体积 | 2,166,816 字节（约 2.07 MiB） |
| `cargo ferrokit check` | clippy（-D warnings）、测试、ad-hoc 签名 bundle、CHECK=all 自检全过 |

## 需求与 Ferrokit 的关系
| 需求 | 结论 | 做法 |
|---|---|---|
| 附属应用、无 Dock 图标 | 原生支持 | `App::menu_bar_only()` |
| 菜单栏图标 | 原生支持图标，但左右键语义需要绕过 | `MenuBarExtra` 只能“点击=菜单”或“点击=面板”，不能左键切换、右键菜单；改用 objc2 自建 `NSStatusItem`（`sendActionOn` 左右键 + `define_class!` 目标对象，右键临时挂 NSMenu 并 performClick） |
| 吊栏面板窗口 | 原生支持创建 | `Window::new().size(600,120).panel(PanelStyle::Hud)` |
| 面板不激活、不自动隐藏、全空间、浮于全屏之上 | 需要绕过 | `Window::panel` 默认“失活即隐藏”且显示会激活；用 `WindowRef::ns()`（逃生口）追加 `NonactivatingPanel` 样式、`setHidesOnDeactivate(false)`、level 25、`CanJoinAllSpaces|FullScreenAuxiliary|IgnoresCycle`，显示用 `orderFrontRegardless` |
| 屏幕顶部居中 | 需要绕过 | `setFrameOrigin` 按 `NSScreen.visibleFrame` 计算 |
| 全局快捷键 ⌃⌥Space | 做不到（Ferrokit 无） | 用 global-hotkey（Carbon），在 `on_launch`（主线程）注册，`spawn_local`+`sleep(40ms)` 轮询 `GlobalHotKeyEvent::receiver()`；注册失败打印 `HOTKEY_CONFLICT` |
| 卡片拖出文件（复制） | 原生支持 | `canvas(..).draggable(|| Some(DragItem::File(path)))`，临时文件启动时写入 `$TMPDIR/proto-shelf-demo.md` |
| 状态 JSON / state.json | 自写 | 手拼 JSON，字段齐全；读 NSWorkspace / NSWindow 状态 |
| `--self-check` | 自写 | `on_launch` 后 1s 切换、再 1s 写状态并 `quit()`；`CHECK=all` 同样触发，并向 stderr 打 `[check] ... PASS` 供 `cargo ferrokit check` 使用 |

## 坑与绕过
1. Ferrokit 启动时无条件 `activateIgnoringOtherApps(true)`，菜单栏应用也会抢前台。绕过：`main()` 里先记下原前台 `NSRunningApplication`，`on_launch` 里 `deactivate()`，若仍 active 则延迟 150ms×3 重新 `activate` 原应用。自检中 app_is_active=false 即由此保证。
2. `cargo ferrokit check` 会以 `CHECK=all` 直接运行应用，应用若不自退出会一直挂住；必须让 CHECK=all 走自检路径并输出 `[check] <name> PASS`。
3. `Window::panel` 创建后改 styleMask 加 `NonactivatingPanel`：自检观测到显示后 app_is_active=false，未见异常，但未在真实全屏应用上验证。
4. 未打包的二进制没有 bundle id，`frontmost_bundle_id` 在本应用为前台时为空串；还原原前台后可见 `com.stablyai.orca`（另一次运行时为 `com.apple.loginwindow`，取决于运行时的真实前台）。
5. objc2 的 `performClick`、`setTarget`、`setAction`、`initWithTitle…` 需要 `unsafe`。

## 没有实测的部分（如实说明）
- 全局快捷键真实按键触发、状态栏左/右键真实点击、卡片拖到访达，均需人工 GUI 交互，本次只验证了编译与 `--self-check`（共享的切换处理函数）；快捷键注册本身未报 `HOTKEY_CONFLICT`。
- 全屏应用之上显示、所有桌面空间可见：仅验证 collection_behavior=321 的数值（CanJoinAllSpaces 1 + IgnoresCycle 64 + FullScreenAuxiliary 256），未肉眼验证。

## 自检结果（out/state.json，release 二进制）
`{"event":"self_check_done","panel_visible":true,"app_is_active":false,"frontmost_bundle_id":"com.apple.loginwindow","panel_level":25,"hides_on_deactivate":false,"collection_behavior":321,...}`，退出码 0。
