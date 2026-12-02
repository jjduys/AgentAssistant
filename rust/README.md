# AgentAssistantRS：AgentAssistant 的 Rust 版

macOS 菜单栏常驻工具：把临时文字、文件和图片挂在屏幕边缘的**吊栏**上随取随用，附带剪贴板历史、截图接收和系统“永不睡眠”开关。
它是 Swift 原版（仓库根目录 `Sources/`）的行为对等重写：**平台无关的核心 crate** 承载全部业务规则，**macOS 外壳 crate** 负责界面与系统能力。
术语见 [GLOSSARY.md](GLOSSARY.md)，规格见 [docs/spec.md](docs/spec.md)，决策见 [docs/adr/](docs/adr/)。

## 构建

要求：macOS 13+、Rust 1.85+（`rustup`）。以下命令都在 `rust/` 目录下执行。

```zsh
cargo build --release -p agentassistant-macos   # 仅编译二进制：target/release/AgentAssistantRS
zsh scripts/build-app.sh                        # 打包 build/AgentAssistantRS.app（release 构建 + Info.plist + AppIcon + ad-hoc 签名）
AARS_BUILD_NUMBER=7 zsh scripts/build-app.sh    # 指定构建号（默认 1；版本号取自 Cargo.toml 的 workspace.package.version）
```

核心跨平台编译检查（需先 `rustup target add x86_64-pc-windows-gnu x86_64-unknown-linux-gnu`）：

```zsh
cargo check -p agentassistant-core --all-features --target x86_64-pc-windows-gnu
cargo check -p agentassistant-core --all-features --target x86_64-unknown-linux-gnu
```

## 运行

```zsh
open build/AgentAssistantRS.app                                  # 正常使用：菜单栏出现图标，无 Dock 图标
build/AgentAssistantRS.app/Contents/MacOS/AgentAssistantRS       # 前台运行（Ctrl-C 结束），便于看日志
… --show                                                         # 启动即展开吊栏
… --data-dir /tmp/aars-try                                       # 指定数据根（优先于环境变量），试用不碰真实数据
```

操作入口：左键菜单栏图标展开/收起吊栏；右键图标弹出功能菜单（永不睡眠、展开/收起、打开最近访问文件、打开剪贴板历史、新建、导入文件…、打开存储目录、设置…、关于、退出）；
默认快捷键 ⌃⌥Space 展开/收起、⌃⌥Return 打开最近文件、⌃⌥V 打开剪贴板历史（可在“设置…”里改）；鼠标移入所选屏幕角落也会展开吊栏。
应用同时安装了主菜单（应用：关于、设置… ⌘,、退出 ⌘Q；编辑：撤销/剪切/复制/粘贴/全选；文件：导入文件… ⌘O、关闭窗口 ⌘W），编辑窗口、设置窗口在前台时可用。

退出保护：永不睡眠切换进行中取消退出；任一编辑窗口保存失败则提示“有文件保存失败，已取消退出。”并取消退出；关闭最后一个窗口不退出。

## 测试

```zsh
zsh scripts/accept.sh                  # 一条命令完整验收（推荐）
cargo test --workspace --all-features  # 核心门面测试（接缝一）
target/debug/AgentAssistantRS --e2e    # 外壳端到端（接缝二）；需先 cargo build -p agentassistant-macos
```

`accept.sh` 依次执行：`cargo fmt --check`、`cargo clippy -D warnings`、`cargo test`、核心 Windows/Linux `cargo check`、构建 `.app`、`codesign --verify`、`Info.plist` 校验、`--e2e`、以隔离数据根真实启动 `.app` 的冒烟；任一步失败即停止并以非零退出。

- **接缝一（核心门面）**：`crates/agentassistant-core/tests/*.rs`，每个功能一个文件；系统接口用 `testing` 特性里的假实现，文件读写在每个测试自己的临时目录真实执行。
- **接缝二（外壳 `--e2e`）**：程序以隔离临时数据根、内存睡眠后端、受控时钟、F17/F18/F19 + ⌃⌥⌘ 测试快捷键启动，驱动真实 AppKit 对象，依次运行 `crates/agentassistant-macos/src/e2e/` 下的场景，打印 `AgentAssistantRS e2e: PASS` 或失败原因，退出码 0/1；90 秒看门狗保证必定自行结束。每个场景开始前受控时钟会对齐回真实时间，场景顺序互不依赖。
- 屏幕锁定时系统不允许任何窗口成为 key 窗口，“吊栏成为 key 窗口”断言会自动降级（日志有说明）；解锁后跑完整断言。
- 多个工作区同时跑 `--e2e` 会抢测试快捷键导致失败，需错开。
- 需要人工在真实系统里确认的项目见 [docs/manual-checklist.md](docs/manual-checklist.md)；验证记录、已知差异与残留风险见 [VALIDATION.md](VALIDATION.md)。

所有测试与 e2e 都使用隔离数据根，绝不读写真实数据目录，不执行真实 `pmset` 写入或授权。

## 数据位置

| 内容 | 位置（`<根>` 为数据根） |
|---|---|
| 数据根 | 优先级：`--data-dir <路径>` > 环境变量 `AGENTASSISTANT_RS_HOME` > `~/Library/Application Support/AgentAssistantRS` |
| 托管文件（存储目录） | `<根>/Files/`（访问记录 `.access-history.json`、剪贴板隐藏记录也在其中） |
| 设置 | `<根>/settings.json` |
| 截图账本 | `<根>/screenshot-history.json` |

Rust 版使用独立数据根与应用标识（`local.agentassistant.rs`），**不读写** Swift 版的 `~/Library/Application Support/TCenter`；文件格式与 Swift 版兼容（见 ADR 0002），可以同时运行对比。两者默认快捷键相同，后启动者会提示“全局快捷键不可用”，这是原版冲突语义。

## 架构

```
用户/系统事件 ─▶ 外壳（tray / hotkeys / shelf / 各功能窗口）─▶ Assistant（门面）─▶ 核心功能模块
                        ▲                                          │
                        └────────── 状态/视图模型 ◀────────────────┘
          外壳 ports/*.rs ──实现──▶ 核心 ports/*.rs（trait）◀──假实现── 核心 testing/*.rs
```

- **核心 `agentassistant-core`**（纯 Rust，不依赖 macOS）：对外只有门面 `Assistant`。系统能力（时钟、回收站、命令执行、截图环境、图片解码、快捷键注册检查）都是注入的接口，可换成假实现测试，也保证能为 Windows、Linux 通过编译检查（ADR 0003）。
- **外壳 `agentassistant-macos`**（二进制 `AgentAssistantRS`）：objc2 + objc2-app-kit 写 AppKit 界面，tray-icon 做菜单栏图标与右键菜单（muda），global-hotkey 做全局快捷键（ADR 0001）。界面与核心都在主线程，0.1 秒 NSTimer 事件泵轮询托盘、菜单、快捷键与后台结果。

目录：

```
rust/
├── Cargo.toml                     # workspace：核心与外壳两个成员
├── README.md  VALIDATION.md       # 本文件；验证记录
├── GLOSSARY.md                    # 术语表
├── resources/                     # Info.plist 模板、AppIcon.icns
├── scripts/                       # build-app.sh（打包 .app）、accept.sh（完整验收）
├── docs/                          # spec.md 规格、architecture.md 模块地图、adr/、research/、tickets/、manual-checklist.md
├── prototypes/                    # 早期原型（不纳入 workspace）
└── crates/
    ├── agentassistant-core/       # 核心：src/（store、settings、clipboard、screenshot、sleep、shelf_policy、assistant/ 门面、ports/、testing/）+ tests/
    └── agentassistant-macos/src/  # 外壳：app/（装配、动作、事件泵）、tray、menu、main_menu、about、hotkeys、shelf/、editor/、add_files、trigger、
                                   #       sleep_menu、clipboard_monitor、settings_window、screenshot_source、dialogs、ports/、e2e/
```

新功能该加在哪里、各文件归属，见 [docs/architecture.md](docs/architecture.md)。

## 与原版的范围差异

不含：编辑器的 CSV 表格、JSON/XML 树状视图、Markdown 预览（文件仍可作为源码编辑）；截图会话的全局按键监听与 `--capture-probe`；Windows/Linux 外壳。完整差异清单见 [VALIDATION.md](VALIDATION.md)。
