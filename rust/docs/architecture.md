# 架构：模块地图与“新功能加在哪里”

决策背景见 [spec.md](spec.md)“实现决策”与 [adr/](adr/)。术语以 [GLOSSARY.md](../GLOSSARY.md) 为准。

## 一句话结构

**核心 crate**（`agentassistant-core`，纯 Rust）承载全部业务规则，对外只有门面 `Assistant`；**外壳 crate**（`agentassistant-macos`，二进制 `AgentAssistantRS`）把 AppKit 事件翻译成门面调用、把结果画到界面上，并实现核心定义的系统接口（ports）。

```
用户/系统事件 ─▶ 外壳（tray / hotkeys / shelf / 各功能窗口）─▶ Assistant（门面）─▶ 核心功能模块
                         ▲                                         │
                         └──────── 状态/视图模型 ◀────────────────┘
                外壳 ports/*.rs ──实现──▶ 核心 ports/*.rs（trait）◀──假实现── 核心 testing/*.rs
```

## 模块地图（括号内为归属任务单）

```
rust/
├── Cargo.toml                      # workspace：两个成员；prototypes/ 排除在外
├── .cargo/config.toml              # MACOSX_DEPLOYMENT_TARGET=13.0
├── resources/                      # Info.plist 模板（__VERSION__/__BUILD__）、AppIcon.icns
├── scripts/
│   ├── build-app.sh                # release 构建 → build/AgentAssistantRS.app → ad-hoc 签名
│   └── accept.sh                   # 验收：step "<名称>" <命令>，一条命令跑完
└── crates/
    ├── agentassistant-core/src/
    │   ├── lib.rs                  # 模块声明（全部已预留，后续不必改）
    │   ├── error.rs                # CoreError::User(用户可见文案) / Io{上下文}
    │   ├── data_root.rs            # DataRoot 解析与派生路径（01）
    │   ├── assistant/              # 门面——核心测试接缝
    │   │   ├── mod.rs              # 结构体 + open()；功能状态字段已预留
    │   │   ├── shelf.rs (01/02)  files.rs (03)  documents.rs (04)  trigger.rs (05)
    │   │   └── sleep.rs (06)  clipboard.rs (07)  settings.rs (08)  screenshot.rs (09)  about.rs (10)
    │   ├── store.rs (01→02/03/04)  documents.rs (03)  shelf_policy.rs (02/05)
    │   ├── sleep.rs (06)  clipboard.rs (07)  settings.rs (08)  screenshot.rs (09)
    │   ├── ports/                  # 系统接口 trait，一个接口一个文件
    │   │   └── clock  trash(04)  command(06)  image(09)  screenshot_env(09)  hotkey_probe(08)
    │   └── testing/                # `testing` 特性：同名假实现 + TempDir + fake_ports()
    │   tests/*.rs                  # cargo test，按功能一个文件
    └── agentassistant-macos/src/
        ├── main.rs                 # 参数分流：--e2e / 普通；模块声明（已预留）
        ├── launch.rs               # --data-dir / --show / --e2e，普通模式数据根解析
        ├── app/
        │   ├── mod.rs              # App 单例：装配 build()、AppConfig（普通/e2e 差异集中处）、with_app()
        │   ├── actions.rs          # 应用级动作 fn(&mut App)：切换/展开/收起吊栏、退出
        │   └── runloop.rs          # 0.1 秒 NSTimer 事件泵，TICK_HOOKS 列表
        ├── tray.rs                 # 菜单栏图标；托盘同步回调（右键先收起吊栏并重建菜单）
        ├── menu.rs                 # 右键菜单：SECTIONS 分区表，菜单项 → fn(&mut App)
        ├── hotkeys.rs              # HotkeyRole → 动作；HotkeyPlan 普通/e2e 两套按键
        ├── shelf/{mod.rs,card.rs}  # 非激活 NSPanel 子类 ShelfPanel 与卡片视图（01→02/03/04/05）
        ├── dialogs.rs              # 错误提示；e2e 下不弹窗、记录文案 take_recorded()
        ├── ports/                  # 核心 ports 的 macOS 实现，同名文件；e2e_ports() 换内存实现
        ├── add_files.rs (03)  editor.rs (04)  trigger.rs (05)  sleep_menu.rs (06)
        ├── clipboard_monitor.rs (07)  settings_window.rs (08)  screenshot_source.rs (09)
        ├── about.rs (10)  main_menu.rs (10)     # 关于对话框；应用主菜单（应用/编辑/文件）
        └── e2e/                    # 外壳测试接缝：mod.rs 框架 + 每个功能一个场景文件
```

## 新功能该加在哪里

| 要做的事 | 改哪里 | 不用改 |
|---|---|---|
| 业务规则 / 持久化 | 核心对应功能文件（如 `sleep.rs`），实现其 `open(&OpenContext)` | `lib.rs`、`assistant/mod.rs` |
| 门面方法 | `assistant/<功能>.rs` 里写 `impl Assistant { … }` | `assistant/mod.rs` |
| 新系统能力 | 核心 `ports/<接口>.rs` 定签名 → 外壳 `ports/<接口>.rs` 真实实现 → `testing/<接口>.rs` 假实现 | `Ports` 字段已预留 |
| 核心测试 | 新建 `tests/<功能>.rs`，用 `testing::fake_ports()` 与 `TempDir` | — |
| 外壳组件 | 外壳 `<功能>.rs`（可改成目录模块），填充已预留的占位结构体 | `App` 字段、`main.rs` 模块声明 |
| 菜单项 | 功能模块写分区 `fn(&App, &mut MenuBuilder)`，插入 `menu.rs` 的 `SECTIONS` | 事件分发 |
| 快捷键 | `hotkeys.rs`：`HotkeyRole` 加变体、`action_for` 绑定、两套 `HotkeyPlan` 给按键 | — |
| 周期性工作 / 后台结果回收 | 功能模块写 `fn(&mut App)`，追加到 `app/runloop.rs` 的 `TICK_HOOKS` | — |
| e2e 与普通模式的差异 | 只改 `AppConfig::e2e()` / `ports::e2e_ports()` | 功能代码里不判断 e2e |
| e2e 场景 | 新建 `e2e/<功能>.rs`（`pub fn run(e: &mut E2e) -> E2eResult`），在 `SCENARIOS` 末尾追加一行 | 框架 |
| 验收检查 | `scripts/accept.sh` 的检查清单追加 `step` 行 | — |

预期的少量合并冲突只在“追加一行”的注册表：`SECTIONS`、`TICK_HOOKS`、`SCENARIOS`、`HotkeyRole`、`accept.sh` 检查清单。解决方法都是两边都保留。

## 约定

- **线程**：界面与核心调用都在主线程；所有回调经 `app::with_app` 拿 `&mut App`，正被占用（重入）时返回 `None`、事件留待下个周期。要上后台线程的接口（`Clock`/`Trash`/`CommandRunner`/`ImageProbe`）是 `Send + Sync` 的 `Arc`，主线程专用的（`ScreenshotEnvironment`/`HotkeyProbe`）用 `Rc`。
- **错误**：核心返回 `CoreError`，`Display` 就是用户可见中文文案；外壳用 `dialogs::show_error` 显示。
- **e2e**：`--e2e` 只用 `--data-dir` 或新建的临时目录，绝不读环境变量和默认数据根；内置 90 秒看门狗，验收脚本另有 120 秒外部时限；用测试快捷键 F17/F18/F19 + ⌃⌥⌘；命令执行为内存实现。场景在闭包外推进事件循环（`e.spin` / `e.wait_until`），不要在 `e.app(|app| …)` 里等待。
- **测试只在两个接缝上写**：核心门面（`cargo test`）与外壳 `--e2e`；只断言外部可见行为。
