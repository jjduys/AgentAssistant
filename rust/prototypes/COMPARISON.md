# 界面框架原型对比结论（PROTOTYPE）

问题与统一验收标准见 [ACCEPTANCE.md](ACCEPTANCE.md)。两份原型由子 Agent 编写，`--self-check` 由主会话独立复跑（2026-12-02）。

| 维度 | proto-objc2（objc2 + tray-icon + global-hotkey） | proto-ferrokit（Ferrokit 0.15.2 + objc2 + global-hotkey） |
| --- | --- | --- |
| 构建 | 通过，冷构建 28 s | 通过，冷构建 22.8 s；`cargo ferrokit check` 全过 |
| 代码量 / unsafe | 245 行 / 14 处 | 254 行 / 10 处（其中 6 处为真实 unsafe 块） |
| 二进制体积 | 约 1.05 MiB | 约 2.07 MiB |
| 最低系统 | 跟随 objc2（可保持 macOS 13） | macOS 15 |
| `--self-check` 复跑 | 退出码 0；panel_visible=true、app_is_active=false、hides_on_deactivate=false、level 25、behavior 273 | 退出码 0；同上，behavior 321 |
| 菜单栏左键开关 / 右键菜单 | tray-icon 原生支持（关掉左键菜单，自己处理左键事件） | Ferrokit 的 MenuBarExtra 做不到，退回 objc2 自建 NSStatusItem |
| 全局快捷键 | global-hotkey | Ferrokit 没有，同样用 global-hotkey |
| 非激活、不自动隐藏面板 | objc2 直接设置 | 通过 `WindowRef::ns()` 退回 objc2 设置 |
| 启动抢焦点 | 无 | Ferrokit 启动时强制激活本应用，需要记下原前台应用、启动后再还回去 |
| 拖出文件 | 自写 NSDraggingSource（只编译通过） | `Canvas::draggable(DragItem::File)` 原生支持（只编译通过） |

未实测（需要人工操作，或给辅助功能授权）：真实 ⌃⌥Space、菜单栏左右键、拖到访达、全屏应用和多桌面下的实际显示。

## 结论（待主人确认）

外壳需要的能力（菜单栏左右键、全局快捷键、非激活面板）Ferrokit 都要退回 objc2 才能做到，还多出“启动抢焦点”的补丁和 macOS 15 的门槛。它真正的优势是原生的表格、树状视图和文本编辑控件，而这些属于本次暂不做的编辑器部分。

推荐：外壳用 objc2 + tray-icon + global-hotkey。以后如果要补编辑器的表格视图和树状视图，再单独评估 Ferrokit。
