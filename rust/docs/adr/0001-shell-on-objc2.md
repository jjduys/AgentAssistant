# 外壳直接用 objc2 + tray-icon + global-hotkey，不用 Ferrokit

外壳要的三项能力——菜单栏左键开关吊栏、右键菜单，全局快捷键，不激活且不自动隐藏的吊栏面板——在 2026-12-02 的原型对比中，Ferrokit 0.15.2 全都要退回 objc2 才能做到，还得补“启动抢焦点”，并把最低系统抬到 macOS 15；objc2 直写的原型代码量相当、体积减半、能保持 macOS 13。因此外壳选 objc2-app-kit 写骨架和面板，tray-icon 做菜单栏图标，global-hotkey 做全局快捷键。

## Considered Options

- **Ferrokit**：原生 NSTableView / NSOutlineView / NSTextView 是真优势，但属于本轮暂不做的编辑器部分；以后补表格、树状编辑时再单独评估。
- **GPUI / egui / Iced / Slint / Tauri**：自绘或网页界面，不是原生控件，复刻非激活浮动面板要额外绕过。
- **Rust + SwiftUI**：界面仍是 Swift，违背“检验 Rust 水准”的目标。

证据：`rust/prototypes/COMPARISON.md`。
