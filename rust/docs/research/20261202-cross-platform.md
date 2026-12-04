# 跨平台（Linux / Windows / macOS）方案调研

日期：2026-12-02。方法：两个子 Agent 用 context7 查各库当前官方文档，context7 没有的查 docs.rs / GitHub README；【明】表示文档写明，【推】表示推断。原始报告见附录 A、B。

## 结论

1. 没有一个 Rust 框架能单独覆盖本工具全部需求。最接近的是 Tauri v2：有不抢焦点、置顶、隐藏任务栏的窗口选项，官方也有全局快捷键和剪贴板插件。缺口：Linux 托盘点击事件不触发；Windows 上不支持“所有工作区可见”；没有官方的拖出文件 API。
2. 可行做法是“平台无关核心 + 每个平台一层系统适配 + 尽量共用跨平台库”。可共用的库：tray-icon、global-hotkey、arboard / clipboard-rs、trash、rfd、notify、drag。
3. Linux Wayland 是主要短板，以下几项由合成器限制，任何框架都绕不开：
   - 置顶和窗口定位：winit 文档写明不支持
   - 全局快捷键：global-hotkey 只支持 X11，Wayland 要走 portal，由用户在系统设置里授权
   - 全局鼠标位置：读不到，所以触发角在 Wayland 上做不了
   - 贴边面板：需要 layer-shell，GNOME 不支持（推断）
4. 有三个功能的含义在不同平台上会变：
   - 永不睡眠：跨平台库（keepawake）只在进程存活期间阻止睡眠，不能像 macOS pmset 那样修改系统级永久设置
   - 截图接收：没有跨平台库，只能每个平台用“监听目录 + 监听剪贴板图片”各写一遍
   - 托盘左键：Linux AppIndicator 后端收不到点击事件，要做左键交互必须用 ksni 后端

## 能力 × 平台速览

| 能力 | Windows | macOS | Linux X11 | Linux Wayland |
| --- | --- | --- | --- | --- |
| 托盘 + 右键菜单 | ✅ tray-icon | ✅ tray-icon | ⚠️ 菜单可用，点击事件需 ksni | ⚠️ 同 X11 |
| 全局快捷键 | ✅ global-hotkey | ✅ global-hotkey | ✅ global-hotkey | ⚠️ 只能用 portal（ashpd） |
| 不抢焦点的置顶面板 | ✅（Tauri focusable / Win 扩展样式，需实测） | ✅ objc2 NSPanel（已用原型验证） | ⚠️ override-redirect / Dock 窗口类型 | ❌ 需要 layer-shell，框架均未提供 |
| 拖出文件 | ✅ drag | ✅ drag / objc2 | ⚠️ drag 需 GTK 窗口 | ❓ 文档未提及 |
| 剪贴板变化与类型 | ✅ clipboard-rs | ✅ objc2 changeCount | ✅ clipboard-rs | ⚠️ 需合成器支持 data-control |
| 触发角（全局鼠标位置） | ✅ | ✅ | ✅ | ❌ |
| 永不睡眠 | ⚠️ 进程级断言，或 powercfg | ✅ pmset 系统级 | ⚠️ 进程级断言（logind） | ⚠️ 同 X11 |
| 截图接收 | ⚠️ 剪贴板（Win+Shift+S）+ 目录监听 | ✅ 已有方案 | ⚠️ 视桌面环境 | ⚠️ 视桌面环境 |
| 回收站 / 文件对话框 | ✅ trash / rfd | ✅ | ✅ | ✅ |

---
## 附录 A：界面框架能力矩阵（原始报告）

### Rust 桌面小工具框架能力矩阵（context7 官方文档查证）

查证日期 2026-12-02。标记约定：【明】= context7 返回的官方文档明确写了；【推】= 由文档片段推断，非原文；「未提及」= 本次查询未返回相关文档（不等于不支持）。
平台缩写：Win / mac / X11 / Wl（Wayland）。库 ID 见文末引用清单，格内用 [编号] 指代。

## 1. 能力矩阵

### 1.1 Tauri v2（tao + wry；窗口 API 与 winit 同源，但自有封装）

| # | 能力 | 结论与平台差异 |
|---|---|---|
| 1 托盘 | 支持（Win/mac）、部分（Linux） | 【明】TrayIconBuilder 有 `menu`、`show_menu_on_left_click`、`on_tray_icon_event`；但 `show_menu_on_left_click` 在 Linux 不支持，TrayIconEvent 在 Linux 不触发（图标与右键菜单仍可用）；Linux 菜单一旦设置不可移除只能改内容 [T1]。X11/Wl 差异：文档未区分。 |
| 2 不抢焦点 | 支持（API）；平台细节部分 | 【明】`WindowBuilder::focusable(bool)` 与 `set_focusable`；macOS 上窗口已获焦后 `set_focusable(false)` 无法取消焦点 [T1]。【推】Win 对应 WS_EX_NOACTIVATE 的映射、Linux 行为：文档片段未说明，需实测。 |
| 3 置顶/全工作区 | 置顶：支持；全工作区：部分 | 【明】`always_on_top` 桌面可用（片段无平台限制说明）；`visible_on_all_workspaces` 在 Windows 不支持 [T1]。Wl 下置顶：文档未提及（【推】受合成器限制，见 winit WindowLevel 在 Wayland 不支持）。 |
| 4 无边框/透明 | 支持 | 【明】`decorations(false)`、`transparent(true)`（需写入 alpha≠1 的颜色）[T1]。平台差异文档未提及。 |
| 5 隐藏任务栏/Dock | Win/Linux：支持；mac：窗口级不支持 | 【明】`skip_taskbar` 在 macOS 不支持 [T1]。mac 的 Accessory 激活策略：本次查询未返回 Tauri 的 `set_activation_policy` / `set_dock_visibility` 文档 → 文档未提及（需另查）。 |
| 6 拖出/拖入文件 | 拖入：支持；拖出：文档未提及 | 【明】拖入有 `onDragDropEvent`（enter/over/drop/leave，payload 含文件路径）[T2]。拖出到外部应用：本次未查到官方 API（社区插件存在，未经 context7 验证，不采信）。 |
| 7 全局快捷键 | 支持（官方插件）；Wl 不支持 | 【明】官方 `global-shortcut` 插件有 JS/Rust 注册 API [T2]。【推】插件依赖 global-hotkey，Cargo.lock 中 Linux 仅依赖 x11rb/xkeysym，无 Wayland 相关 crate → 仅 X11/XWayland [P1]（间接证据，非文档明文）。 |
| 8 剪贴板 | 读写：支持；变化监听：文档未提及 | 【明】官方 `clipboard-manager` 插件：read/write text、image、html、clear [P1][T2]。无变化监听 API。 |
| 9 屏幕边缘定位/多屏 | 支持（Win/mac/X11）；Wl 文档未提及 | 【明】`current_monitor`、`available_monitors`、`Monitor::position`（相对更大虚拟屏幕区域）[T3]。set_position 在 Wl 的限制：Tauri 文档片段未提及；【推】同 winit：Wl 不支持 [W1]。 |
| 10 Wl 限制 | 见第 3 节 | 全局快捷键（间接）、定位/置顶（推断自 winit）。 |

### 1.2 egui / eframe（底层 winit）

| # | 能力 | 结论与平台差异 |
|---|---|---|
| 1 托盘 | 不支持（框架自带） | 文档未提及托盘；本次 eframe 查询无结果。【推】需第三方 tray-icon crate，未经 context7 验证。 |
| 2 不抢焦点 | 部分 | 【明】`with_active(bool)` 仅控制初始焦点，Android/iOS/X11/Wayland/Orbital 不支持（即 X11/Wl 无效，Win/mac 有效）[E1][W1]。运行期 NOACTIVATE 等价：文档未提及。 |
| 3 置顶/全工作区 | 置顶：部分；全工作区：文档未提及 | 【明】`with_always_on_top` / `with_window_level`；winit 注明 WindowLevel 在 Wayland 不支持，且 eframe 称其只是对 OS 的 hint [E1][E2][W1]。visible-on-all-workspaces：未提及。 |
| 4 无边框/透明 | 支持 | 【明】`with_decorations(false)`、`with_transparent(true)`、`App::clear_color` 控制 alpha；官方 custom_window_frame 示例 [E1]。 |
| 5 隐藏任务栏/Dock | 部分 | 【明】winit：Windows 有 `with_skip_taskbar`；macOS 有 `ActivationPolicy::Accessory`（`EventLoopBuilderExtMacOS::with_activation_policy`）[W2]。【推】eframe 是否暴露这些扩展项，本次 context7 未确认（eframe 有 event_loop_builder 钩子的说法未经查证）；X11 skip-taskbar：未提及。 |
| 6 拖出/拖入文件 | 拖入：支持；拖出：不支持/未提及 | 【明】`with_drag_and_drop(true)`，`raw.dropped_files` / `hovered_files`；Windows 上禁用 drag-and-drop 时 dropped_files 恒空 [E1]。拖出：文档未提及。winit Wl 拖入：iced 文档明写 Wayland "Not implemented"（同为 winit）[I3]。 |
| 7 全局快捷键 | 不支持（框架自带） | 文档未提及；窗口内键盘事件有，非全局。 |
| 8 剪贴板 | 读写：支持；监听：未提及 | 【明】Cut/Copy/Paste 事件与 `clipboard_shortcuts` 选项 [E3]；输出文本走 egui 的 copied_text（本次未返回，未采信）。变化监听：文档未提及。 |
| 9 定位/多屏 | 部分 | 【明】`with_position` 在 Android/Wayland 不支持；macOS 为内容区 inner 位置，Windows/X11 为外框 outer 位置 [E1][E2]；winit `set_outer_position` Wl 不支持 [W1]。 |
| 10 Wl 限制 | 见第 3 节 | 置顶、定位、初始 active、拖入（winit 层）。 |

### 1.3 Slint

| # | 能力 | 结论与平台差异 |
|---|---|---|
| 1 托盘 | 支持（官方内置） | 【明】`SystemTrayIcon` 元素，含 `Menu`、`clicked()` 回调；Linux/BSD 左键触发（具体手势由桌面环境决定）；Windows 左键触发、右键开菜单；macOS 仅在未挂菜单时左键触发，挂了菜单则弹菜单、不触发 clicked [S1]。→ mac 上“左键单独处理 + 右键菜单”不可同时用（需不挂 Menu，另做菜单，【推】）。 |
| 2 不抢焦点 | 文档未提及（原生属性） | 无专属属性；可经 `with_winit_window_attributes_hook`（unstable-winit-030）/ `WinitWindowAccessor::with_winit_window` 取到 winit 窗口再调平台扩展 [S2][S3]。winit `with_active` X11/Wl 不支持 [W2]。 |
| 3 置顶/全工作区 | 置顶：支持（WM 支持时）；全工作区：文档未提及 | 【明】`Window.always-on-top`："on window managers supporting it" [S4]。Wl：【推】受 winit 限制。 |
| 4 无边框/透明 | 支持 | 【明】`Window.no-frame`；透明背景走 `background`（本次片段未单独返回，【推】）[S4]。 |
| 5 隐藏任务栏/Dock | 经 winit 钩子 | 文档未提及原生属性；可经 winit 钩子用 `with_skip_taskbar`(Win) / `ActivationPolicy::Accessory`(mac)（后者作用于 EventLoopBuilder，Slint 是否开放：未提及）。 |
| 6 拖出/拖入文件 | 官方 DragArea/DropArea（较新） | 【明】`DragArea`（allow-copy/move/link、drag-image）/`DropArea`；payload 为 `data-transfer`，文档称“abstracts over the file-type transfer mechanisms supported by each platform”，需宿主语言回调构造 [S5]。【推】可承载文件，但“文件 URL 拖到文件管理器”的具体平台支持，文档片段未明写，需实测。 |
| 7 全局快捷键 | 不支持/未提及 | 文档未提及。 |
| 8 剪贴板 | 文档未提及 | 本次未返回。 |
| 9 定位/多屏 | 部分 | 【明】`Window::set_position`：物理屏幕坐标，Wayland 等窗口系统不可用 [S6]。多显示器枚举：未提及（可经 winit 窗口取）。 |
| 10 Wl 限制 | 见第 3 节 | set_position 明写 Wayland 不可用。 |

### 1.4 Iced

| # | 能力 | 结论与平台差异 |
|---|---|---|
| 1 托盘 | 文档未提及 | 无内置托盘。 |
| 2 不抢焦点 | 文档未提及 | `window::Settings` 字段（size/position/visible/decorations/transparent/blur/level/icon/platform_specific/exit_on_close_request）无 focusable/active 项 [I1]。 |
| 3 置顶/全工作区 | 置顶：支持（API）；全工作区：文档未提及 | 【明】`Settings.level: Level` 与 `window::set_level`（可运行期改）[I1][I2]。Wl：【推】同 winit 不支持。 |
| 4 无边框/透明 | 支持 | 【明】`decorations`、`transparent`；`blur` 仅 macOS/Linux 且需 transparent [I1]。 |
| 5 隐藏任务栏/Dock | 部分 | 【明】`PlatformSpecific` 仅列 `application_id`、`override_redirect`（X11，绕过 WM）[I4]（版本可能随文档页而异）；skip-taskbar / Accessory：文档未提及。 |
| 6 拖出/拖入文件 | 拖入：支持（X11/Win/mac）；Wl 不支持；拖出：未提及 | 【明】`window::Event::FileHovered/FileDropped/FilesHoveredLeft`，Wayland “Not implemented” [I3]。 |
| 7 全局快捷键 | 不支持（窗口内） | 【明】`keyboard::listen()` 仅获取应用内未被消费的键盘事件 [I1]。 |
| 8 剪贴板 | 读写：支持；监听：未提及 | 【明】`clipboard::read/read_text/read_html/read_files/read_image/write`（read_files 可读文件列表）[I1]。 |
| 9 定位/多屏 | 部分 | 【明】`window::move_to`（逻辑坐标）、`Position::Specific` [I1][I2]；多显示器枚举：未提及；Wl：【推】同 winit 不可用。 |
| 10 Wl 限制 | 见第 3 节 | 拖入明写未实现。 |

### 1.5 GPUI（Zed）

| # | 能力 | 结论与平台差异 |
|---|---|---|
| 1 托盘 | 文档未提及 | 仅查到 `set_menus`（应用菜单栏）[G1]，无托盘 API。 |
| 2 不抢焦点 | 部分 | 【明】`WindowOptions.focus: bool`（创建时是否聚焦）、`show: bool` [G2]；运行期 NOACTIVATE 等价：未提及。 |
| 3 置顶/全工作区 | 部分/未提及 | 【明】`WindowKind::PopUp`："appears above all other windows"；还有 Normal、Floating（置于父窗口之上）[G3]；全工作区：未提及；平台差异未写。 |
| 4 无边框/透明 | 支持 | 【明】`titlebar: Option<…>`、`WindowBackgroundAppearance::{Opaque,Transparent,Blurred}`（Blurred “not always supported”）；`window_decorations` 仅 Wayland，可能被忽略 [G2]。 |
| 5 隐藏任务栏/Dock | 文档未提及 | 无 skip-taskbar / Accessory 相关返回。 |
| 6 拖出/拖入文件 | 拖入：支持；拖出：文档未提及 | 【明】`FileDropEvent::{Entered,Pending,Submit,Exited}`，含 `ExternalPaths` [G4]。拖出外部：未提及。 |
| 7 全局快捷键 | 文档未提及 | 仅应用内键位；未返回全局热键。 |
| 8 剪贴板 | 读写：支持；监听：未提及 | 【明】`ClipboardItem`；Wayland 后端 `write_to_clipboard` 需窗口有鼠标/键盘焦点才会生效（源码片段）[G5]。→ 【推】无焦点面板场景写剪贴板在 Wl 可能失败。 |
| 9 定位/多屏 | 部分 | 【明】`window_bounds`（屏幕坐标）、`display_id`（选择显示器）[G2]；Wl 限制未提及。 |
| 10 Wl 限制 | 见第 3 节 | 剪贴板需焦点；`window_decorations` 仅 Wl 且可被忽略。 |

### 1.6 Dioxus Desktop（tao + wry，与 Tauri 同栈）

| # | 能力 | 结论与平台差异 |
|---|---|---|
| 1 托盘 | 支持（0.6 起官方，社区贡献） | 【明】0.6 发布说明：“System tray support … proper support for System Trays again” [D1]；API 与左键/右键细节：本次文档未返回 → 未提及。 |
| 2 不抢焦点 | 文档未提及 | 可经 `Config::with_window(WindowBuilder)` 与 `use_window` 触达底层窗口 API [D2]，具体属性本次未返回。 |
| 3 置顶/全工作区 | 文档未提及 | 同上，【推】取决于 tao WindowBuilder（未经 context7 验证）。 |
| 4 无边框/透明 | 支持（无边框）；透明：未提及 | 【明】0.2 说明 “entirely borderless desktop apps”[D3]。 |
| 5 隐藏任务栏/Dock | 文档未提及 | — |
| 6 拖出/拖入文件 | 拖入：支持；拖出：未提及 | 【明】0.5 起原生集成文件拖放到事件系统 [D4]。 |
| 7 全局快捷键 | 文档未提及 | 本次未返回 use_global_shortcut 文档。 |
| 8 剪贴板 | 文档未提及 | 本次未返回。 |
| 9 定位/多屏 | 文档未提及 | 经 `use_window` 触达底层窗口。 |
| 10 Wl 限制 | 文档未提及 | — |

## 2. 各框架结论（本场景：无焦点顶栏面板）

- **Tauri v2**：托盘与窗口 API 最全（focusable / always_on_top / skip_taskbar / 拖入 / 官方全局快捷键与剪贴板插件）。短板：Linux 托盘事件不触发、`visible_on_all_workspaces` Win 不支持、skip_taskbar mac 不支持（需自行设 Accessory）、拖出文件官方无 API。
- **egui/eframe**：窗口属性大多透传 winit，透明/置顶/拖入可用；无托盘、无全局快捷键、无拖出；`with_active` 在 X11/Wl 无效。需大量配套 crate，无焦点面板可控性弱。
- **Slint**：唯一内置较完整托盘（含 clicked 平台差异）和 DragArea/DropArea；`always-on-top`、`no-frame` 属性化；平台级窗口属性需经 unstable winit 钩子。Wl 定位明写不可用。
- **Iced**：`level`/`transparent`/`decorations` 与剪贴板 API 清晰，Wl 拖入明写未实现；无托盘、无 focusable、无全局快捷键，PlatformSpecific 项很少。
- **GPUI**：`WindowKind::PopUp`、`focus:false`、透明背景接近面板需求，拖入有；无托盘、无 skip-taskbar、无全局热键文档；Wl 剪贴板需焦点；生态/文档偏 Zed 内部。
- **Dioxus Desktop**：与 Tauri 同栈（tao/wry），有托盘与原生拖入；但 context7 文档对窗口属性、快捷键、剪贴板几乎没有覆盖，能力需回到 tao/wry 文档核实。

## 3. Wayland 普遍限制

- 【明】winit：`WindowLevel`（置顶/置底）在 Wayland 不支持 [W1]；`set_outer_position` Wayland 不支持 [W1]；`with_active`（初始焦点）X11/Wayland 均不支持 [W2]。→ 基于 winit 的 egui、Iced、Slint（winit 后端）、均继承。Tauri 的 `always_on_top` 文档片段未注明限制，【推】底层同样受合成器约束。
- 【明】Slint `Window::set_position`：Wayland 等窗口系统“not available” [S6]；egui `with_position` Wayland 不支持 [E1]。
- 【明】Iced：拖入 FileHovered/FileDropped Wayland “Not implemented”（winit 层事件）[I3]。
- 【推】Tauri 全局快捷键：global-hotkey 在 Linux 仅 x11rb 依赖，纯 Wayland 不可用（Cargo.lock 间接证据）[P1]。
- 【明】GPUI Wayland 剪贴板写入仅在存在鼠标/键盘聚焦窗口时执行（源码）[G5]。
- 【推】“屏幕顶部边缘贴靠、无焦点、全工作区置顶”的面板在 Wayland 的标准实现是 wlr-layer-shell（层级 overlay/top、anchor、keyboard-interactivity none）；本次 context7 查询的六个框架文档均未提及 layer-shell 集成（GPUI 仅有 `window_decorations` 之类 Wayland 选项），故视为“文档未提及”，需要时应另行评估（如 gtk-layer-shell / smithay-client-toolkit 自建窗口）。GNOME(mutter) 不支持 layer-shell（【推】，非本次文档所得，需另行核实）。
- X11 侧补充（【明】）：winit 提供 `WindowType::Dock`（_NET_WM_WINDOW_TYPE）与 `with_override_redirect`，可用于顶栏面板 [W3]；Slint 可经 winit 钩子使用，Iced 的 `override_redirect` 已内置 [I4]。

## 4. 未解决/需实测项

1. Tauri：`set_activation_policy`、`set_dock_visibility`、拖出文件、Win NOACTIVATE 行为（本次未得文档）。
2. Slint：`DragArea` 的 data-transfer 是否对应文件 URL 拖出到 Finder/Explorer/Nautilus。
3. 所有框架：剪贴板“变化监听”官方均无；需轮询或系统 API（Win AddClipboardFormatListener / mac changeCount 轮询 / X11 XFixes）。
4. Dioxus：窗口属性与快捷键需读 tao/wry/dioxus-desktop 的 docs.rs。

## 5. 引用清单（context7 library ID 与文档 URL）

| 编号 | context7 library ID | 文档 URL |
|---|---|---|
| T1 | /websites/rs_tauri | https://docs.rs/tauri/latest/tauri/window/struct.WindowBuilder.html ；https://docs.rs/tauri/latest/tauri/tray/struct.TrayIconBuilder.html ；https://docs.rs/tauri/latest/tauri/tray/enum.TrayIconEvent.html ；https://docs.rs/tauri/latest/tauri/webview/struct.WebviewWindow.html |
| T2 | /tauri-apps/tauri-docs | https://github.com/tauri-apps/tauri-docs/blob/v2/src/content/docs/plugin/global-shortcut.mdx ；.../plugin/clipboard.mdx ；.../packages/tauri/packages/api/src/webview.ts |
| T3 | /websites/rs_tauri | https://docs.rs/tauri/latest/tauri/window/struct.Monitor.html |
| P1 | /tauri-apps/plugins-workspace | https://github.com/tauri-apps/plugins-workspace/blob/v2/Cargo.lock ；.../plugins/clipboard-manager/README.md |
| E1 | /emilk/egui | https://github.com/emilk/egui/blob/main/crates/egui/src/viewport.rs ；.../crates/egui/src/data/input/raw_input.rs ；.../examples/file_dialog/src/main.rs ；.../examples/custom_window_frame/src/main.rs |
| E2 | /websites/rs_eframe_eframe | https://docs.rs/eframe/latest/eframe/struct.WindowAttributes.html |
| E3 | /websites/rs_eframe_eframe | https://docs.rs/eframe/latest/eframe/struct.NativeOptions.html |
| W1 | /websites/rs_winit_winit | https://docs.rs/winit/latest/winit/window/enum.WindowLevel.html ；winit Window::set_outer_position（docs.rs） |
| W2 | /websites/rs_winit_winit | https://docs.rs/winit/latest/winit/window/struct.WindowAttributes.html ；https://docs.rs/winit/latest/winit/platform/macos/enum.ActivationPolicy.html ；https://docs.rs/winit/latest/winit/platform/macos/trait.EventLoopBuilderExtMacOS.html |
| W3 | /websites/rs_winit_winit | https://docs.rs/winit/latest/winit/platform/x11/enum.WindowType.html |
| S1 | /websites/slint_dev | https://docs.slint.dev/latest/docs/slint/reference/window/systemtrayicon/ |
| S2 | /websites/slint_dev | https://docs.slint.dev/latest/docs/rust/slint/struct.BackendSelector |
| S3 | /websites/rs_slint_slint | https://docs.slint.dev/latest/docs/rust/slint/winit_030/trait.WinitWindowAccessor |
| S4 | /websites/slint_dev | https://docs.slint.dev/latest/docs/slint/reference/window/window/ |
| S5 | /websites/slint_dev | https://docs.slint.dev/latest/docs/slint/reference/drag-and-drop/dragarea/ ；.../guide/development/drag-and-drop/ |
| S6 | /websites/slint_dev | https://docs.slint.dev/latest/docs/rust/slint/struct.Window |
| I1 | /iced-rs/iced | https://github.com/iced-rs/iced （window::Settings、clipboard、keyboard::listen） |
| I2 | /websites/rs_iced_iced | https://docs.rs/iced/latest/iced/window/fn.set_level.html ；.../fn.move_to.html |
| I3 | /iced-rs/iced | https://github.com/iced-rs/iced/blob/master/core/src/window/event.rs |
| I4 | /websites/rs_iced_iced | https://docs.rs/iced/latest/iced/window/settings/struct.PlatformSpecific.html |
| G1 | /websites/rs_gpui | https://docs.rs/gpui/latest/gpui/struct.Context.html（set_menus） |
| G2 | /websites/rs_gpui | https://docs.rs/gpui/latest/gpui/struct.WindowOptions.html ；https://docs.rs/gpui/latest/gpui/enum.WindowBackgroundAppearance.html |
| G3 | /websites/rs_gpui | https://docs.rs/gpui/latest/gpui/enum.WindowKind.html |
| G4 | /websites/rs_gpui | https://docs.rs/gpui/latest/gpui/enum.FileDropEvent.html |
| G5 | /websites/rs_gpui | https://docs.rs/gpui/latest/src/gpui/platform/linux/wayland/client.rs.html |
| D1 | /dioxuslabs/docsite | https://github.com/dioxuslabs/docsite/blob/main/docs-src/blog/src/release-060.md |
| D2 | /dioxuslabs/docsite | https://github.com/dioxuslabs/docsite/blob/main/docs-src/0.7/src/guides/platforms/desktop.md ；https://docs.rs/dioxus/latest/dioxus/struct.LaunchBuilder.html |
| D3 | /dioxuslabs/docsite | .../docs-src/blog/src/release-020.md |
| D4 | /dioxuslabs/docsite | .../docs-src/blog/src/release-050.md |

方法说明：每项均为 context7 `query-docs` 返回的片段；窗口 API 平台限制取自 docs.rs 的 Platform-specific 说明；标【推】者不是文档明文。

## 附录 B：系统能力 crate（原始报告）

### 跨平台 Rust 桌面小工具：系统能力 crate 调研

调研日期 2026-12-02。图例：✅（文档明确支持）；⚠️（有限制，见备注）；❌（文档明确不支持）；？（文档未提及）；〔推〕（本文推断，非文档原文）。
说明：Firecrawl 搜索额度耗尽，第 8 项（截图检测）未能做网络检索，结论为 〔推〕 + 已读 crate 文档的组合推导。

## 一、能力 × 平台矩阵

| # | 能力 | 候选 crate | Win | macOS | Linux X11 | Linux Wayland |
|---|---|---|---|---|---|---|
| 1 | 系统托盘 | tray-icon | ✅ 含 Click/DoubleClick/Enter/Move/Leave | ✅ 含 Click/Enter/Move/Leave | ⚠️ AppIndicator 后端：无任何事件；ksni 后端：仅左键 activate、中键 | ⚠️ 同 X11（走 D-Bus SNI，依赖桌面环境有托盘宿主；文档未专门讲 Wayland） |
| 1 | 系统托盘 | ksni（纯 SNI） | ❌ | ❌ | ✅ | ？文档未提及 Wayland；GNOME 需 AppIndicator 扩展 |
| 1 | 系统托盘 | system-tray（jakestanger，SNI+DBusMenu） | ？ | ？ | ✅ | ？ |
| 2 | 全局快捷键 | global-hotkey | ✅ 需 Win32 消息循环 | ✅ 需主线程事件循环 | ✅ 仅 X11（x11rb） | ❌ 文档写明不支持 |
| 2 | 全局快捷键 | ashpd（GlobalShortcuts portal） | ❌ | ❌ | ⚠️ 〔推〕 | ✅ 接口存在（需合成器/portal 后端实现） |
| 3 | 剪贴板读写 | arboard | ✅ | ✅ | ✅ | ⚠️ 需开 `wayland-data-control` 特性，且合成器须支持 data-control 协议 |
| 3 | 剪贴板读写+监听+类型列表 | clipboard-rs | ✅ | ✅ | ✅（表中为 Linux(X11)） | ？README 未提及 Wayland |
| 3 | 仅监听变化 | clipboard-master | ✅ 事件（隐藏窗口） | ⚠️ 轮询 changeCount | ✅ x11_clipboard | ✅ wl-clipboard-rs（README 仅列出所用 crate） |
| 3 | 读写文本 | copypasta | ✅ | ✅ | ✅ | ✅（fork 自 rust-clipboard，加了 Wayland） |
| 4 | 应用拖出文件 | drag（CrabNebula） | ✅ | ✅ | ⚠️ 仅经 GTK | ？README 未区分，经 GTK 实现 |
| 5 | 阻止睡眠 | keepawake | ✅ SetThreadExecutionState | ✅ IOPMAssertion | ✅ D-Bus ScreenSaver + logind inhibit | ？README 未提 Wayland（走 D-Bus，〔推〕可用） |
| 5 | 阻止睡眠 | nosleep | ？ | ？（提到进程退出时释放） | ？docs.rs 仅构建了 Linux | ？ |
| 6 | 回收站 | trash | ✅ | ✅ | ✅ freedesktop 1.0 | ✅ 〔推〕与显示协议无关；另有 portal 后端 |
| 7 | 文件对话框 | rfd | ✅ | ✅ | ✅ GTK 或 XDG Portal 后端 | ⚠️ README 未提 Wayland；portal 后端〔推〕为 Wayland 首选 |
| 8 | 截图检测 | 无现成 crate（见下） | — | — | — | — |
| 9 | 文件监听 | notify | ✅ ReadDirectoryChangesW | ✅ FSEvents（或 kqueue 特性） | ✅ inotify | ✅ inotify（与显示协议无关〔推〕） |
| 10 | 鼠标位置轮询 | mouse_position | ✅ | ✅ | ✅ x11-dl | ？ 文档未提 Wayland，依赖 x11-dl〔推〕仅 X11/XWayland |
| 10 | 鼠标位置轮询 | device_query | ✅ GetCursorPos | ⚠️ 需辅助功能权限 | ✅ XQueryPointer（返回窗口相对坐标） | ❌ 需 X display，否则 None |
| 10 | 鼠标全局监听 | rdev | ✅ | ⚠️ 需辅助功能权限，否则静默无回调 | ✅ listen 基于 X11 | ❌ listen 不工作；grab 用 evdev 可用但需 root/input 组 |

## 二、逐项结论

1. 托盘：首选 tray-icon（`/tauri-apps/tray-icon`）。Linux 若用 AppIndicator 后端则完全没有点击事件，仅右键出菜单；若启用 ksni 后端，可收到左键（activate）与中键 Click，但 `rect` 为空；`menu_on_left_click`、`menu_on_right_click`、`rect()`、tooltip 在 Linux 上均不支持。要在 Linux 做“左键切换窗口”必须选 ksni 后端。
2. 全局快捷键：global-hotkey 在 Linux 仅 X11，文档明写 Wayland 不支持；Wayland 方案是 ashpd 的 `GlobalShortcuts`（create_session → bind_shortcuts → receive_activated），触发键由用户在 portal 弹窗里确认，`preferred_trigger` 仅为提示，不保证被采用。合成器是否实现该 portal 后端，官方接口文档未说明，需按目标桌面实测。
3. 剪贴板：arboard 读写文本/图片/HTML/文件列表，Linux 需开 `wayland-data-control` 并在纯 Wayland 且合成器无 data-control 时失效（建议 XWayland 回退）；无变化监听。监听用 clipboard-master（仅回调，macOS 轮询）或 clipboard-rs 的 `ClipboardWatcherContext`。能列出类型的只有 clipboard-rs（`available_formats()`，可再 `get_buffer("<类型>")`），因此“忽略密码管理器隐藏类型”的实现应基于 clipboard-rs；arboard 文档中未找到类型列表或读取隐藏标记的 API（只有写入侧 `SetExtWindows::exclude_from_history`）。具体该忽略的类型名（如 org.nspasteboard.ConcealedType、ExcludeClipboardContentFromMonitorProcessing、x-kde-passwordManagerHint）不在这些 crate 文档中，属 〔推〕 / 需另行核对平台规范。
4. 拖出文件：drag crate 支持 Win/macOS/Linux(GTK)，Linux 需 `gtk::ApplicationWindow`，README 明写“因 GTK 实现，winit 在 Linux 上暂不能使用”；X11/Wayland 区别文档未提及。
5. 阻止睡眠：keepawake 是“进程存活期间断言”型（macOS `IOPMAssertionCreateWithName`、Windows `SetThreadExecutionState`、Linux logind/ScreenSaver D-Bus），随对象 drop 释放，不修改系统永久设置，符合需求。`sleep(true)`（显式睡眠）受限：通常需接交流电，Modern Standby 机器上无效。pmset disablesleep / powercfg 属系统级永久修改，上述 crate 均不做，文档中也未见相关 crate。nosleep 的文档过于简略，不建议作为首选。
6. 回收站：trash crate，Linux 默认 freedesktop 1.0，可选 XDG portal 后端（portal 不支持符号链接，且无法静默失败）；macOS 使用 Finder 还是 NSFileManager 的细节文档未提及。
7. 文件对话框：rfd，Linux 可选 GTK 或 XDG Portal 后端，Wayland 文档未提及；同步与异步 API 均有，主线程要求文档未提及。
8. 截图检测：未发现跨平台 crate（检索额度耗尽，只能说“未发现”，不是“已确认不存在”）。可行做法均为 〔推〕：①用 notify 监听截图落盘目录——macOS 默认桌面（可由 `defaults read com.apple.screencapture location` 读取）、Windows 的 Pictures\Screenshots（Win+PrtSc 与截图工具保存时）、Linux 各桌面（如 GNOME/KDE 的 Pictures 目录）；②Win+Shift+S 与 macOS Cmd+Ctrl+Shift+4 默认只进剪贴板不落盘，需用剪贴板监听（clipboard-master/clipboard-rs）并检测“出现图片且来源为截图”；两种方式都无法 100% 区分“截图”与“普通复制图片”。
9. 文件监听：notify（`/notify-rs/notify`），三端原生后端；注意 FSEvents 根路径数量上限、inotify 队列溢出会发出 `Flag::Rescan`，网络文件系统须用 PollWatcher（后者为 〔推〕，本次读到的文档列出“所有平台可轮询”）。
10. 鼠标位置：Wayland 下没有全局光标位置的标准接口，上述 crate 均依赖 X11（文档对 device_query、rdev 明确；mouse_position 文档未提 Wayland）。屏幕角落触发在 Wayland 的可行性需另想（如 compositor 专用协议或 layer-shell 热区窗口，均为 〔推〕，未在本次文档中验证）。macOS 的 device_query、rdev 需要“辅助功能”权限。

## 三、Wayland 普遍限制

- 全局快捷键：必须走 xdg-desktop-portal GlobalShortcuts，由用户授权并在合成器 UI 绑定；无法静默注册任意组合键（global-hotkey 文档明写不支持）。
- 全局鼠标位置与全局输入监听：X11 API 方案不工作；rdev 的 `grab` 走 evdev，需 root 或 input 组（文档明确）。
- 剪贴板：非焦点读取与监听依赖 data-control 协议（arboard 文档明确，不是所有合成器支持），否则需回退 XWayland。
- 托盘：不属于 Wayland 核心协议，依赖 StatusNotifierItem 宿主（GNOME 需 AppIndicator 扩展，来自 ksni README 的示例说明）。
- 拖出文件：drag 在 Linux 依赖 GTK，Wayland 行为文档未提及。
- 窗口定位/置顶等（与你的角落触发、弹窗位置相关）：本次文档未覆盖，〔推〕 Wayland 下受合成器限制。

## 四、引用清单

- context7：`/tauri-apps/tray-icon`（托盘事件按后端的发射行为、Linux 不支持项）
- context7：`/tauri-apps/global-hotkey`（平台表，Wayland 不支持）
- context7：`/bilelmoussaoui/ashpd`（GlobalShortcuts 方法与信号）
- context7：`/1password/arboard`（wayland-data-control、exclude_from_history）
- context7：`/websites/rs_keepawake_keepawake`（Builder 选项）
- context7：`/ostrosco/device_query`（平台差异、权限）
- context7：`/notify-rs/notify`（后端、FSEvents 上限、Rescan）
- https://github.com/segevfiner/keepawake-rs（各平台机制与 sleep 限制）
- https://github.com/ChurchTao/clipboard-rs（available_formats、watcher、X11 超时）
- https://github.com/DoumanAsh/clipboard-master（平台实现）
- https://github.com/alacritty/copypasta（Wayland 支持，API 仅 get/set）
- https://github.com/crabnebula-dev/drag-rs（Linux 经 GTK）
- https://github.com/Narsil/rdev（Wayland 限制、macOS 权限）
- https://docs.rs/mouse_position/latest/mouse_position/（x11-dl/winapi/core-graphics）
- https://github.com/iovxw/ksni（SNI 实现，GNOME 需扩展）
- https://docs.rs/trash/latest/trash/（freedesktop/portal 后端）
- https://github.com/Byron/trash-rs（平台范围）
- https://github.com/PolyMeilex/rfd（GTK/Portal 后端）
- https://docs.rs/nosleep/latest/nosleep/（简略）
- https://docs.rs/arboard/latest/arboard/trait.GetExtLinux.html
- https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.GlobalShortcuts.html（GlobalShortcuts 接口）
- context7 `/jakestanger/system-tray` 仅在 resolve 结果中见到描述，未读文档。
