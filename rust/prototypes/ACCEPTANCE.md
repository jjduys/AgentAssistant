# 界面框架原型对比：统一验收标准（PROTOTYPE，用完即弃）

要回答的问题：在 Rust 里，菜单栏图标 + 全局快捷键 + 不抢焦点的吊栏面板 + 拖出文件，能否在同一个事件循环里一起工作？objc2 直写与 Ferrokit 哪个代价更低？

两个原型实现**完全相同**的行为：

1. 以附属应用运行（无 Dock 图标，等价 LSUIElement / Accessory 激活策略）。
2. 菜单栏图标：左键切换吊栏面板显示；右键弹出菜单，至少含“切换吊栏”“退出”。
3. 全局快捷键 ⌃⌥Space 切换吊栏面板。快捷键被占用时打印 `HOTKEY_CONFLICT`。
4. 吊栏面板：屏幕顶部居中，约 600×120；显示时**不激活本应用**、不抢走当前前台应用的焦点；本应用不在前台时面板**不自动隐藏**；在所有桌面空间可见、可浮在全屏应用之上（canJoinAllSpaces + fullScreenAuxiliary 或等价）。
5. 面板里有一张卡片，对应一个临时文件 `$TMPDIR/proto-shelf-demo.md`（启动时创建）；把卡片拖到访达或其他应用时，以文件 URL 形式拖出（复制语义）。
6. 状态可观测：每次面板显示/隐藏、快捷键触发、菜单点击，都向 stdout 打一行 JSON，并覆盖写入 `<原型目录>/out/state.json`，字段至少有：
   `event`、`panel_visible`、`app_is_active`、`frontmost_bundle_id`、`panel_level`、`hides_on_deactivate`、`collection_behavior`、`ts`。
7. 自检模式 `--self-check`：启动 1 秒后用与快捷键相同的处理函数切换显示面板，再过 1 秒写出状态并退出（退出码 0）。用于无人值守验证。

度量（写进各自的 `NOTES.md`）：代码行数、`unsafe` 出现次数、直接依赖数、`cargo build --release` 冷构建耗时、二进制体积、遇到的坑与绕过办法、哪些需求做不到。
