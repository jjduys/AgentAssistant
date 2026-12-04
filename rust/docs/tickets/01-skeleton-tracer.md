# 01: 骨架与示踪弹：菜单栏图标 + 快捷键 + 吊栏列出托管文件

**What to build:** 建立 Cargo workspace（核心 crate + macOS 外壳 crate）和后续任务共用的模块布局。应用以附属应用启动：菜单栏出现模板图标，左键切换吊栏，右键弹出只含“退出 AgentAssistant”的菜单，⌃⌥Space 切换吊栏。吊栏为非激活面板，列出数据根 `Files/` 下文件的文件名（每个一张最简卡片）。数据根按“`--data-dir` > `AGENTASSISTANT_RS_HOME` > 默认”解析。提供构建 `.app` 的脚本、`--e2e` 测试框架（含一条断言）、验收脚本骨架（fmt、clippy、test、核心跨平台 check、构建、e2e）。

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] 核心 crate 只依赖纯 Rust，`cargo check -p <核心> --target x86_64-pc-windows-gnu` 与 `x86_64-unknown-linux-gnu` 通过
- [ ] 核心门面 `Assistant` 已存在，能以给定数据根打开并返回文件名列表；有对应 `cargo test`
- [ ] 外壳按功能拆分文件（应用装配、菜单栏、快捷键、吊栏、对话框、e2e 等），后续任务各改各的文件
- [ ] 构建脚本产出 `AgentAssistantRS.app`，Info.plist 含 `local.agentassistant.rs`、`LSUIElement`、最低 13.0，通过 `codesign --verify` 与 `plutil -lint`
- [ ] `--e2e` 在隔离数据根下创建吊栏并断言其可见且未激活本应用，打印 `AgentAssistantRS e2e: PASS`，退出码 0
- [ ] 验收脚本一条命令跑完上述全部检查
