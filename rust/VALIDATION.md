# 验证记录：AgentAssistant Rust 版（任务单 10 整体验收）

日期：2026-12-02　分支：`rust/t10-final`　版本：0.1.0（`Cargo.toml` workspace.package.version）　环境：macOS（Darwin 27.2.0），**验收期间屏幕处于锁定状态**（`ioreg` 的 `CGSSessionScreenIsLocked=true`）。

## 1. 验证命令与结果

| 命令 | 结果 |
|---|---|
| `zsh rust/scripts/accept.sh`（连续 3 次） | 3 次均以退出码 0 通过（每次 10 个检查步骤全部通过） |
| 其中 `cargo fmt --all --check` | 通过 |
| 其中 `cargo clippy --workspace --all-targets --all-features -- -D warnings` | 0 个警告 |
| 其中 `cargo test --workspace --all-features` | **180 通过 / 0 失败 / 1 忽略**（核心 crate 的 14 个集成测试文件与 1 个库内单元测试；外壳 crate 无单元测试，其行为由 e2e 覆盖）。忽略的 1 项是真实访达回收站的手动测试（`#[ignore]`，会真实移动文件，不在自动验收内） |
| 其中核心 `cargo check` 到 `x86_64-pc-windows-gnu` 与 `x86_64-unknown-linux-gnu` | 通过 |
| 其中 `zsh scripts/build-app.sh` + `codesign --verify --strict` + `plutil -lint` 与 Info.plist 键校验 | 通过（标识 `local.agentassistant.rs`、`LSUIElement=true`、最低系统 13.0、已声明文档类型） |
| 其中 `.app --e2e` | `AgentAssistantRS e2e: PASS`，11 个场景全部 ok，单次约 17 秒（受控时钟，无真实长等待） |
| 其中隔离数据根真实启动冒烟 | 进程存活、生成 `Files/`、`--data-dir` 优先于环境变量，SIGTERM 正常结束 |
| 额外：`.app --e2e` 连跑 10 次 | 10/10 通过（用于确认稳定性，含此前间歇失败的“吊栏成为 key 窗口”） |

首次（冷缓存）各步骤用时：fmt 0 秒、clippy 1 秒、test 8 秒、Windows/Linux check 各 1 秒、构建 .app 17 秒、e2e 17 秒、冒烟 1 秒。

本任务单新增的断言：

- 核心 `tests/about.rs` 4 项（关于标题含“Rust 版”、版本与构建号；正文逐行对照原版；三个快捷键分别标可用/不可用；设置变化反映到正文）；`tests/controlled_clock.rs` 增 1 项（`realign` 对齐回真实时间）。
- e2e 新场景“菜单、关于、退出保护”：右键菜单完整顺序与标题（含测试快捷键后缀、暂停快捷键后的“（全局快捷键不可用）”后缀恢复）、状态行 NSMenuItem tooltip 等于核心 `sleep_status_tooltip()`、图标悬停提示、应用主菜单结构（应用/编辑/文件）、关于文本各状态、经应用委托 `applicationShouldTerminate`（与 ⌘Q 同一路径）验证退出保护两种情况（睡眠切换中取消且不提示；编辑窗口保存失败提示“有文件保存失败，已取消退出。”并取消，恢复可写后放行并已保存）、关闭最后窗口不退出、Reopen 展开吊栏、`--show` 展开吊栏（无 `--show` 不展开）。

## 2. 前序遗留的处理

| 遗留 | 处理 |
|---|---|
| 06：永不睡眠状态行 tooltip 未显示 | 已处理：`App::refresh_menu` 在重建菜单后，直接取托盘 NSMenu 的第 0 项设置 `toolTip`（muda 0.22 无接口）；e2e 读回断言 |
| 07/08：菜单分组顺序 | 已处理：`menu.rs` 的分区表整理为 永不睡眠｜展开/收起、打开最近访问文件、打开剪贴板历史｜新建、导入文件…｜打开存储目录、设置…、关于｜退出（行为清单 §6，`App.swift:127-143`）；原来缺失的“展开 / 收起挂载线”“打开最近访问文件”两项补上；退出项显示 ⌘Q |
| 05/08：`TriggerBlock::About` 接线 | 已处理：关于显示/关闭时 `set_block`，去掉 `allow(dead_code)` |
| 09：e2e 场景顺序依赖 | 已消除：核心 `ControlledClock::realign()` 把受控时钟对齐回真实时间，`e2e::run_scenarios` 在每个场景开始前调用；“截图接收”已特意移到推进时钟的“触发角”场景之后，仍通过 |
| 07：“吊栏展开后应成为 key 窗口”稳定性 | 已定位：根因是**屏幕锁定**时窗口服务器不允许任何窗口成为 key（此前的间歇失败与此相关，本次验收环境恰处锁屏，未改动前 100% 复现）。改为：断言前等待最多 2 秒；锁屏时降级为只断言面板 `canBecomeKeyWindow`，日志打印说明；解锁时仍做完整断言。完整断言在解锁环境下的结果未在本次验证（见残留风险），列入人工清单第 62 项 |
| 05：关于/收起时钟可注入压缩 e2e | 此前已用受控时钟压缩，e2e 总时长约 17 秒，未再改动 |

## 3. 原版行为与 Rust 版的已知差异

来自前序任务单交接（CARRYOVER“已知差异”）与规格“原版已知小问题照搬不修”，以及本次范围：

| 项 | 原版（Swift） | Rust 版 | 影响 |
|---|---|---|---|
| 保留天数写盘 | `apply_settings` 写盘原样，加载时才夹到 1–30 | 写盘前就夹到 1–30 | 界面只提供 1–30 的选项，不可达 |
| 超长文字判断 | 按字素簇计数 | 按 Rust 字符数（`char`）计数 | 仅组合字符（如带附加符号的字母、emoji 序列）恰在 100 万边界时有差异 |
| 编辑器视图 | CSV 表格、JSON/XML 树、Markdown 预览 | 全部以源码文本编辑（规格范围外） | 功能缺口；数据不受影响 |
| 截图会话开启来源 | 含 ⇧⌘3/4/5 全局按键监听 | 不做全局按键监听（需辅助功能授权，规格范围外），只靠截图工具通知与工具栏窗口检测 | 仅按键而没有工具启动通知的路径可能漏开会话 |
| `--capture-probe` 探针 | 有 | 无 | 仅开发工具 |
| 数据位置与标识 | `…/TCenter`，原标识 | `…/AgentAssistantRS`，`local.agentassistant.rs` | 刻意隔离，可与 Swift 版同时运行；两者默认快捷键相同，后启动者提示“全局快捷键不可用” |
| 关于标题 | `AgentAssistant <版本>（构建 <号>）` | `AgentAssistant（Rust 版）<版本>（构建 <号>）` | 刻意加标识 |
| 关于弹出时机 | 菜单收起后异步弹出 | 菜单点击由事件泵分发，同样在菜单收起后弹出；模态在 `with_app` 借用之外显示，事件泵定时器在 common 模式，模态期间 tick 照常运行（审查修复） | 无 |
| 退出保护的提交输入焦点 | 保存前 `makeFirstResponder(nil)` 提交输入法组合 | 直接保存文本视图当前字符串 | 输入法未确认的组合文字可能不在退出保存里 |
| 退出路径 | 菜单与 ⌘Q 都走委托 | 右键“退出”先在动作里检查再请求系统退出（委托此时无法再借用 App，放行）；⌘Q 与 Dock 退出走委托 | 两条路径的检查逻辑相同（同一函数），行为一致 |
| 菜单栏图标提示 | 随设置刷新 | 同（本次补齐，设置保存、快捷键重注册后随菜单重建刷新） | 无 |
| 回收站 | 真实废纸篓 | 同；e2e 与单元测试用内存实现 | 真实废纸篓只在人工清单中验证 |
| 剪贴板快捷键回落后不再查冲突 | `Settings` 加载校验：⌃⌥V 冲突时回落到 ⌃⌥⇧V，回落后不再检查它与另两个快捷键是否冲突 | 同样照搬（行为对等，不修改；`AppSettings::from_json` 的回落分支） | 仅在设置文件被手工改成与 ⌃⌥V、⌃⌥⇧V 同时冲突时出现，界面保存路径会校验冲突，不可达 |
| 新建文档名以“.”开头 | 原版会写出隐藏文件，随后打开失败，且文件永不在吊栏显示 | 写盘前拒绝，提示“文档名称不能以“.”开头” | 刻意偏离：避免产生无法管理的隐藏文件 |
| 原版小问题（照搬） | ①访问记录以文件名为键，同名替换/移出再放回继承旧访问时间；②剪贴板去重只比最新一条；③超长按字符数而非字节；④CSV 编码无尾换行；⑤JSON 日期编码在三个文件中不一致 | 同样照搬 | 为保证行为对等，不在本轮修正 |

## 3.1 代码审查修复记录

| # | 问题 | 处理与测试 |
|---|---|---|
| 1 | `NSApplication::activate()` 仅 macOS 14+，最低支持 13 | `add_files.rs`、`sleep_menu.rs` 改为 `activateIgnoringOtherApps(true)`（`#[allow(deprecated)]`），全仓已无 `.activate()` 调用于 NSApplication |
| 2 | 只读源文件导入失败并留副本；截图重复导入 `X 2.png`… | `Store::import_file` 以只读方式设置修改时间，后续失败删除副本；`create` 记录失败同样删除。测试：`store::import_robustness::{read_only_source_can_be_imported_with_modified_time_set, failed_import_leaves_no_copy_behind, failed_create_leaves_no_file_behind}`、`screenshot::repeated_failed_screenshot_imports_never_create_numbered_copies` |
| 3 | 唯一 NSTimer 只在默认模式，模态在借用内运行 | 定时器加入 `NSRunLoopCommonModes`；模态（关于、导入面板、新建命名框、错误提示）经 `dialogs::defer/modal_flow` 在借用之外运行。e2e“模态期间事件泵”：真实弹出错误框，模态期间写入命名剪贴板，断言 tick 仍把它记录（已验证：改回默认模式则该场景失败）。非交互模式下仍同步记录，不影响其他 e2e |
| 4 | 以“.”开头的新建文档名 | 核心 `create_document` 写盘前拒绝（原版同样有问题，见第 3 节）。测试：`add_files::document_name_starting_with_dot_is_rejected_before_writing` |
| 5 | 账本回滚失败时状态被覆盖、会话标志卡住 | 回滚持久化失败时 `cancel()` 并显示“截图记录无法读取，已暂停自动挂载；可用 ⌘V”。测试：`screenshot::tests::rollback_persist_failure_cancels_session_and_reports_ledger_unavailable` |
| 6 | 开始录入不结束其他录入器、失焦残留导致保存误拒 | `begin_recording` 先结束同窗口其他录入器、拿不到第一响应者则不进入录入；保存前清理已失焦的录入器。e2e“设置窗口”新增断言（已验证去掉清理则失败） |
| 7 | 剪贴板快捷键回落后不查冲突 | 照搬原版，不改代码，记入第 3 节 |

## 3.2 独立审查修复记录（H1、M1–M4；分支 `rust/review2-fixes`）

测试数字更新：`cargo test` 仍为 180 通过 / 0 失败 / 1 忽略（本轮缺陷都在外壳，核心无新增用例）；e2e 场景由 11 增至 14（新增“永不睡眠菜单原地更新”“拖入离开保持拖拽状态”“右键菜单打开期间不触发角展开”），并在“菜单、关于、退出保护”场景内新增 2 个子检查；验收脚本新增 3 步（正式构建 clippy、构建 e2e 测试包、正式包不含 e2e），共 13 步。每个问题都先写出能复现缺陷的测试并确认失败，再修复。

| 问题 | 提交 | 测试（层） | 修复前失败证据 | 未覆盖点 |
|---|---|---|---|---|
| H1 右键菜单每 5 秒被重建 | `9a4dcb1` | e2e `sleep::run_in_place`（场景“永不睡眠菜单原地更新”）：含 working 来回切换与一个完整 5 秒周期，断言 `App.menu_rebuilds` 不变、标题与启用状态、工作中两项禁用 | “重建了 6 次” | 未在真实弹出的菜单上实机观察（不合成鼠标）；改为原地 `set_text/set_enabled` 与 `setToolTip` |
| M2 拖入时指针离开清掉拖拽状态 | `daafac9` | e2e `trigger::run_drag_exit`：向吊栏画布发真实的 `draggingExited:` / `concludeDragOperation:`，鼠标键按着、指针在吊栏外超过 3 秒，断言不收起；放下后 3 秒才收起 | “拖入后指针离开吊栏不应清除拖拽状态” | `draggingEntered:` 需要真实 `NSDraggingInfo`，以 `set_dragging(true)` 代替；未做真实拖放。拖拽在别处结束时靠核心“采样到鼠标键松开即清除”兜底 |
| M1 菜单打开期间触发角仍展开 | `354b487` | e2e `trigger::run_status_menu_open`：发真实的 `NSMenuDidBeginTrackingNotification`/`End` 通知（object 为当前 NSMenu），断言打开期间进入触发角不展开、关闭后恢复 | “右键菜单打开期间进入触发角不应展开吊栏” | muda 已占用 NSMenu delegate，改用通知；通知由测试发出，未用真实右键弹出验证通知确实由系统发出（按 AppKit 文档与 tray-icon 的 `setMenu`+`performClick` 路径推断） |
| M3 退出/关闭保护被绕过 | `165a37d` | e2e `menus::busy_borrow_terminate`、`busy_borrow_close`：在 `with_app` 占用期间调用委托的 `applicationShouldTerminate` 与 `windowShouldClose`；借用释放后重检（保存失败取消并提示，可写则放行并已保存） | “App 被占用时不应直接允许退出”“App 被占用时关闭窗口不应直接放行” | 延后答复 `replyToApplicationShouldTerminate` 的真实退出未自动化（e2e 用 `retry_pending_terminate` 观测结论，避免真的退出）；右键“退出”动作内触发的延后路径只经同一函数覆盖 |
| M4 e2e 入口与 testing 替身进正式包 | `7513ffc` | `scripts/check-release-no-e2e.sh`（accept 步骤“正式包不含 e2e”）：正式二进制带 `--e2e --data-dir <隔离目录>` 启动，断言不进入 e2e、仍常驻、哨兵文件仍在，且 `strings` 里无 `--e2e`/e2e 文案/testing 替身类型名 | 对修复前的正式二进制运行：“哨兵文件被删除：sentinel.txt” | e2e 另加 `--data-dir` 必须在系统临时目录之下的保护；正式构建里为 e2e 专用观测接口整体 `allow(dead_code)`（带 feature 的 clippy 仍查死代码） |

## 3.3 N1 修复记录（右键菜单“退出”卡死；分支 `rust/n1-quit-fix`，基于 `2c5d25e`）

测试数字更新：`cargo test` 仍为 180 通过 / 0 失败 / 1 忽略（缺陷在外壳，核心无新增用例）；e2e 场景仍为 14 个，“菜单、关于、退出保护”场景内新增 1 个子检查 `menus::menu_quit_protection`；验收脚本新增 1 步“e2e：经右键菜单真实退出”，共 14 步。修复后 `zsh rust/scripts/accept.sh` 连续 3 次以退出码 0 通过（每次 14 步全部通过，e2e PASS，经菜单真实退出用时 0.5–0.6 秒）。

| 项 | 内容 |
|---|---|
| 根因 | `app/actions.rs` 的 `quit` 由事件泵 tick 在 `with_app` 借用内执行（`app/runloop.rs:43` → `menu.rs:219`），检查通过后就地调用 `terminate:`。委托 `terminate_reply`（`add_files.rs:294`）借不到 App，答复 `TerminateLater`；`terminate:` 随即在模态运行循环里同步等待 `replyToApplicationShouldTerminate`，借用永不释放。tick 定时器此时正处在自己的回调里，不会再次触发，于是 `run_deferred` 与延后重检都不执行，应用卡死。实测证据：在修复前的代码里临时给 tick 与 `terminate_reply` 加探针输出（已撤回），触发菜单退出后只出现 1 次 tick（即执行退出的那次）和 1 次 `terminate_reply busy=true`，此后约 19 秒内 tick 一次也没有触发，直到看门狗结束进程 |
| 提交 | `86b975e` |
| 修复 | `quit` 检查通过后用 `app::defer` 登记 `terminate:`：tick 释放借用后的 `run_deferred` 里再请求退出，委托借到 App 按退出保护重检并当场答复 `TerminateNow` |
| 测试 | ① 子进程测试 `scripts/e2e-quit.sh`（accept 步骤“e2e：经右键菜单真实退出”）+ e2e 模式 `--e2e-quit`（`e2e/quit.rs`）：隔离数据根由脚本 `mktemp` 创建并删除；进程内打开编辑窗口留下未保存改动，对右键菜单“退出 AgentAssistant”的原生 NSMenuItem 调用 `performActionForItemAtIndex:`（与用户点选相同：muda target-action → 菜单事件 → tick 执行 `actions::quit`）；外层脚本判定退出码 0、总耗时 ≤ 15 秒、出现“触发”与 `NSApplicationWillTerminateNotification` 两行标记、无 FAIL、未保存改动已落盘。进程内只触发不下结论：触发后 10 秒仍在运行打印 FAIL 并以 1 退出，卡死时由 20 秒看门狗以 1 退出。② e2e `menus::menu_quit_protection`：经同一真实菜单项退出时，睡眠切换中静默取消、保存失败提示“有文件保存失败，已取消退出。”并保留窗口；误放行会让进程真实退出、整套 e2e 打印不出 PASS |
| 修复前失败证据 | 对修复前代码运行 `scripts/e2e-quit.sh`：`e2e-quit: 触发右键菜单项“退出 AgentAssistant”` 之后 `AgentAssistantRS e2e: FAIL: 超时（20 秒）`，`退出码 1，用时 20.4 秒`，脚本报“进程应由 AppKit 真实退出（退出码 0），实际退出码 1”“应在 15 秒内退出，实际 20.4 秒”“AppKit 没有发出‘将要退出’通知”。修复后同一脚本：`退出码 0，用时 1.0 秒` |
| M3 保护保持 | 委托 `terminate_reply` 与编辑窗口 `on_should_close` 未改动：系统从外部发起退出且借不到 App 时仍答复 `TerminateLater` 并延后重检，关闭编辑窗口的保护不变；现有 `menus::busy_borrow_terminate`、`busy_borrow_close` 原样通过。变异验证：撤回 M3 退出改动（占用时直接 `TerminateNow`）后整套 e2e 失败于“App 被占用时不应直接允许退出”。保存失败取消退出在委托路径（`quit_protection_save_failure`、`busy_borrow_terminate`）与菜单路径（`menu_quit_protection`）都有断言 |
| N2 结论 | 修复后消除，且原描述的“每 0.1 秒提示音”在 N1 卡死状态下并不会发生：上面的探针显示卡死期间 tick 不再触发，`run_deferred` 不执行，延后的 `performClose` 根本没有被重试（是卡死，不是反复拦截）。修复后能让 App 长时间被占用的路径已不存在：模态（关于、导入面板、命名框、错误提示）经 `dialogs::defer/modal_flow` 在借用之外运行，`terminate:` 也已移到借用之外；全仓 `runModal` 只出现在这些借用外的模态任务里。延后 `performClose` 只在借用释放后执行一次，此时按正常保护逻辑判定，只有保存失败才拦下（与未占用时一致）。未做实机听音验证 |
| 未覆盖点 | 未用真实鼠标点选菜单项（不合成系统级事件），以 `performActionForItemAtIndex:` 代替，从 NSMenu 往下的路径与真实点选相同；⌘Q（主菜单 `PredefinedMenuItem::quit`，不经借用）与 Dock/关机发起的退出未自动化；若以后出现“在 `with_app` 借用内运行嵌套运行循环、期间系统发起退出”的路径，委托的 `TerminateLater` 同样依赖 tick 重检，而 tick 若正是嵌套循环的外层回调就不会再触发，需要另行处理 |

## 3.4 设置窗口无法保存快捷键（真机缺陷；分支 `rust/hotkey-probe-fix`，基于 `f8ccc16`）

现象（主人真机）：设置窗口把“打开最近访问文件”录成 ⌥A 后保存，提示“快捷键被系统或其他应用占用，请更换组合键。”，任何快捷键改动都保存不了。

测试数字更新：`cargo test` 仍为 180 通过 / 0 失败 / 1 忽略（缺陷在外壳，核心无新增用例）；e2e 场景由 14 增至 15（新增“设置保存经真实试注册”）；验收步骤仍为 14 步（新场景在“e2e”一步里运行），单次 e2e 约 27–28 秒。修复后 `zsh rust/scripts/accept.sh` 连续 3 次以退出码 0 通过（每次 14 步全部通过，e2e PASS）。

| 项 | 内容 |
|---|---|
| 根因 | 保存时核心 `apply_settings` 对三个快捷键逐个调用 `HotkeyProbe::can_register`（`agentassistant-core/src/assistant/settings.rs:42`）。正式实现 `GlobalHotkeyProbe` 每次调用都 `GlobalHotKeyManager::new()`（修复前 `agentassistant-macos/src/ports/hotkey_probe.rs:17`），而应用启动时 `Hotkeys::new` 已建了常驻管理器（修复前 `hotkeys.rs:230`）。global-hotkey 0.10.0 在 macOS 上每个管理器都向应用事件目标 `InstallEventHandler` 同一个处理函数（`global-hotkey-0.10.0/src/platform_impl/macos/mod.rs:59`），同一进程第二次创建失败，库把它包成 `last_os_error()`（同文件 `:69`，显示为 `No such process (os error 3)`，错误码并非真实原因）。`new()` 失败时试注册返回 false，于是任何组合都判为“被占用”。单元测试与 e2e 都用 `FakeHotkeyProbe`，真实实现从未被执行 |
| 复核方式 | ① 独立复现：最小程序先建管理器 A，再 `new()` 得到 `OsError(Os { code: 3 … })`；用 A 注册/注销测试组合成功；A 释放后再 `new()` 成功。② 跨进程：进程甲注册 ⌃⌥⌘F16 期间，进程乙注册同组合得到 `AlreadyRegistered`，甲退出后乙成功（global-hotkey 以 `kEventHotKeyExclusive` 注册）。③ 下面的 e2e 在修复前代码上失败，提示与真机完全相同 |
| 提交 | `ffbae4a` |
| 修复 | `hotkeys::shared_manager()`：进程唯一的管理器（`OnceLock`，首次在主线程创建，进程结束前不释放）；常驻注册 `Hotkeys` 与试注册 `GlobalHotkeyProbe` 共用它。设置窗口打开期间常驻快捷键已 `suspend`，试注册不会把自己判为冲突；关闭或保存后 `reload_hotkeys` 按设置重新注册（未改动） |
| 测试 | e2e 场景“设置保存经真实试注册”（`e2e/hotkey_probe.rs` 的 `hotkey_probe::run`）：e2e 的试注册换成 `E2eHotkeyProbe`——只对测试专用组合 ⌃⌥⌘F13/F14/F15/F16 走真实 `GlobalHotkeyProbe`，其余组合视为可注册（绝不真实注册 ⌃⌥Space、⌃⌥Return、⌃⌥V、⌥A）。① 常驻管理器已注册 ⌃⌥⌘F17–F19 的情况下打开设置窗口（断言常驻快捷键已暂停），经设置窗口保存按钮保存 ⌃⌥⌘F13/F14/F15：断言保存成功、窗口关闭、设置生效、常驻快捷键恢复。② 占用判定：启动占用者子进程（本程序 `--e2e-hold-hotkey`，自己的管理器独占 ⌃⌥⌘F16，20 秒自限）后，断言 `GlobalHotkeyProbe.can_register(⌃⌥⌘F16)` 为 false、经保存按钮保存被拒且提示占用、设置不变；占用者退出后同一组合保存成功（证明拒绝来自占用者）。③ 恢复默认设置收尾 |
| 修复前失败证据 | 只加测试、未改实现时运行 e2e：`AgentAssistantRS e2e: FAIL: 设置保存经真实试注册: 未被占用的组合应保存成功并关闭窗口，提示：快捷键被系统或其他应用占用，请更换组合键。` 修复后该场景 `ok`，整套 `PASS` |
| 未覆盖点 | 真实组合（⌥A、⌃⌥Space 等）在主人机器上的保存只能实机确认；不带独占标志注册的其他应用（如部分旧应用）不会让试注册失败，此时保存成功但按键可能被对方截走（未与 Swift 原版的判定方式比对）；`cargo test` 层没有真实试注册用例（global-hotkey 要求在主线程创建管理器，cargo 测试线程不是主线程），由 e2e 覆盖 |

## 3.5 单击吊栏卡片要点多次才能打开（真机缺陷，任务单 11；分支 `rust/t11-single-click`，基于 `92759d4`，已合并 `b752355`）

现象（主人真机，基于 `e4f31a6`）：单击吊栏上的文字类文档卡片要点多次才能打开；期望单击一次即打开（用户故事 75）。

测试数字更新：`cargo test` 仍为 180 通过 / 0 失败 / 1 忽略（缺陷在外壳，核心无新增用例）；e2e 场景增至 16（新增“单击吊栏卡片即打开”，含任务单 12 合入后的场景）；验收步骤 14 步。合并 `b752355` 后 `zsh rust/scripts/accept.sh` 连续 3 次以退出码 0 通过（每次 14 步全部通过、e2e 16 个场景全部 ok，单次约 41–46 秒，e2e 一步约 30 秒）。另：修复 A 后、修复 B 前的一轮连续验收中，1 次因并行工作区抢占测试快捷键失败（环境，非本缺陷），1 次即根因 B 的偶发失败。

| 项 | 内容 |
|---|---|
| 根因 A（文字卡片，确定性） | 文字卡片的摘录标签用 `NSTextField::wrappingLabelWithString` 创建（`agentassistant-macos/src/shelf/card.rs:331`），AppKit 的 wrappingLabel 默认 `selectable=YES`。摘录占卡片中部大部分面积，单击落在它上面时被文本框拿去开始选字（字段编辑器 `NSTextView` 成为吊栏第一响应者），`CardView` 的 `mouseDown:`/`mouseUp:` 都收不到，不入队“打开”。第 2 次单击才落到卡片上——与“要点多次”一致 |
| 根因 B（文字与图片卡片，吊栏不是 key 窗口时） | 吊栏不是 key 窗口时（例如编辑窗口正持有 key，或关闭窗口后 AppKit 把 key 交给别的窗口），`NSWindow sendEvent:` 只问**命中视图**的 `acceptsFirstMouse:`。单击命中的是缩略图 `NSImageView` 或标签（默认 NO），第一下只用来让吊栏成为 key，卡片收不到点击。`CardView` 自己的 `acceptsFirstMouse` 返回 true 却从未被问到，这正是任务单里“已实现 acceptsFirstMouse 仍打不开”的原因 |
| 为何此前没测出 | 其他 e2e 场景用 `Card::click()` 直接调用打开处理函数，绕过了命中测试与事件分发 |
| 取证方式 | ① 探针（`[DEBUG-t11]`/`[DEBUG-t11b]` 临时日志，已删除）：摘录标签 `selectable=true editable=false`；修复 A 前第 1 次合成单击命中 `NSTextField`，`CardView mouseDown/mouseUp` 均未打印，之后吊栏第一响应者为 `NSTextView`；第 2 次单击才打印 `CardView mouseUp` 并打开。② 变异实验 A：只加 `label.setSelectable(false)`，第 1 次单击即 `mouseDown`→`mouseUp` 并打开。③ 根因 B 的发现：修复 A 后连跑验收，第 2 次在图片卡片上失败；把场景循环 6 轮×3 次单击、并用占满全部 CPU 核心的空转进程加压，两次各复现 1/18，探针显示失败时 `front=true panel.key=false keyWindow=NSWindow`（刚关闭的编辑窗口仍持有 key），`CardView mouseDown` 未打印，多等 5 秒仍未打开（排除超时过短）。④ 把该状态做成确定性步骤（展开吊栏后让编辑窗口 `makeKeyWindow`）：连续 2 次稳定失败；变异实验 B：只加 `CardView` 的 `hitTest:` 重写，连续 2 次通过，探针显示命中视图变为 `AgentAssistantRSCardView` 并收到 `mouseDown`→`mouseUp`。⑤ 排除项：单击后吊栏仍可见（非收起逻辑吞掉）；受控时钟冻结期间卡片不重建（非重建替换视图） |
| 提交 | `e543837`（修复 A 与场景）、`56b7f14`（修复 B 与场景扩展）；其间合并集成分支 `b752355`（任务单 12 标签页） |
| 修复 | A：摘录标签 `setSelectable(false)`（`card.rs:334`，只用于展示）。B：`CardView` 重写 `hitTest:`（`card.rs:78`），卡片内的点（× 按钮及其内部除外）都命中卡片本身，于是 `acceptsFirstMouse` 问到的是卡片、`mouseDown/mouseUp` 直接到卡片；悬停跟踪区、× 按钮、拖出不受影响。B 也使 A 的文本框不再被命中，A 保留为语义修正 |
| 测试 | e2e 场景“单击吊栏卡片即打开”（`e2e/single_click.rs` 的 `single_click::run`）：冻结时钟，经触发角真实展开吊栏（非激活面板、触发与收起采样照常运行），指针停在卡片上；在本进程内构造按下与抬起两个 `NSEvent`（windowNumber 为吊栏面板），放进本应用事件队列，由事件循环取出后经 `NSApplication sendEvent:` 分发（不直接调用处理函数，无系统级事件注入）。三次单击：① 本应用不在前台、吊栏是 key，点文字卡片摘录；② 编辑窗口持有 key（吊栏不是 key），点图片卡片缩略图；③ 同 ②，点文字卡片底部文件名标签。每次断言单击一次即打开，且该文档窗口在编辑标签组中是选中的标签（`tabGroup.selectedWindow`） |
| 修复前失败证据 | 修复 A 前（只加场景）：`e2e: 单击 单击打开.md（Body）：命中视图 NSTextField` / `AgentAssistantRS e2e: FAIL: 单击吊栏卡片即打开: 单击一次吊栏上的 单击打开.md 卡片（Body）应打开该文档（命中视图 NSTextField，吊栏可见=true）`（两次相同）。修复 B 前（已有修复 A）：`e2e: 单击 单击打开.png（Body，Editor("单击打开.md")）：命中视图 NSImageView，吊栏 key=false` / `AgentAssistantRS e2e: FAIL: 单击吊栏卡片即打开: 单击一次吊栏上的 单击打开.png 卡片（Body，Editor("单击打开.md")）应打开该文档（命中视图 NSImageView，单击前吊栏 key=false，吊栏可见=true）`（两次相同）。修复后三次单击均通过，整套 `PASS` |
| 未验证项 | ① 点击事件由本进程放进事件队列，没有经过窗口服务器（不做系统级注入）；本应用不在前台、真实鼠标点在非激活面板上时窗口服务器如何投递首次点击，需主人真机确认；② 屏幕锁定时场景只打印“单击打开卡片 未验证”并跳过，不计为通过（本轮验收时屏幕未锁定，场景完整执行）；编辑窗口无法取得 key 时 ②③ 打印“未验证”跳过；③ 剪贴板历史卡片与文字卡片同一构造路径，未单独点击；④ 其他 e2e 场景仍用 `Card::click()` 直接调用处理函数，只有本场景走真实事件分发 |

### 正式实现从未或只部分被测试执行的系统接口与适配（清单，本轮不补测）

| 端口 / 适配 | 正式实现位置 | 测试用的替身 | 未被执行的风险 | 建议的补测方式 |
|---|---|---|---|---|
| `HotkeyProbe` | `agentassistant-macos/src/ports/hotkey_probe.rs` `GlobalHotkeyProbe` | 核心 `testing::FakeHotkeyProbe`；e2e `E2eHotkeyProbe` | 本轮已补到测试组合；真实组合与非独占注册者未验证 | 实机保存 ⌥A、⌃⌥⇧V 等；与 Swift 版同时运行时保存同一组合应被拒 |
| `CommandRunner` | `ports/command.rs` `ProcessCommands`（pmset / osascript） | 核心 `ScriptedCommands`、`MemoryPmset`；e2e `e2e_power()`（`MemoryPmset`） | 进程启动、参数拼接、输出编码与退出码、osascript 授权框取消时的返回值从未真实执行，“永不睡眠”切换可能在真机全部失败 | cargo 集成测试只跑无副作用命令（`/usr/bin/pmset -g` 只读、不存在的程序、非零退出码），断言 `CommandOutput`；写入与授权路径只能人工 |
| `Trash` | `ports/trash.rs` `FinderTrash` | `MemoryTrash` | 只有 `#[ignore]` 手动测试，自动验收从不执行 | 保留手动测试；发版前手动 `cargo test -p agentassistant-macos -- --ignored` |
| `ScreenshotEnvironment` | `ports/screenshot_env.rs` `SystemScreenshotEnv::system()` | 核心 `MemoryScreenshotEnv`；e2e 用 `isolated(dir)` | `system()` 分支（读 `com.apple.screencapture` 偏好、默认目录回落、“截图到剪贴板”判定、通用剪贴板 changeCount/快照）从未执行；冒烟只构造不触发 | 把偏好读取改为可传入偏好域，用临时域测解析与回落；剪贴板快照改为可传入剪贴板，用命名剪贴板测 |
| `ImageProbe` | `ports/image.rs` `AppKitImages` | 核心 `FakeImages` | e2e 用真实实现，截图场景只经过“可解码”分支；“不可解码”分支未执行 | e2e 截图场景加一个非图片字节的 `.png`，断言不导入 |
| `Clock` | `ports/clock.rs` `LocalClock` | `FakeClock`；e2e `ControlledClock` 包着 `LocalClock` | `now`/`utc_offset_secs` 经 e2e 委托执行；夏令时切换等边界未测 | 低优先；必要时对 `utc_offset_secs` 做固定时刻的单元测试 |
| 全局快捷键键码映射 | `hotkeys.rs` `code_for_key_code` / `hotkey_for` | e2e 只注册 F13–F19 | 字母、数字、Return、Space 等映射从未经真实注册或对照，错一个就是“快捷键不可用” | cargo 单元测试对照 Carbon `kVK_*` 常量逐项断言（纯函数，不需主线程） |
| 通用剪贴板轮询 / ⌘V | `clipboard_monitor.rs`（`poll_general`）、`add_files.rs` `paste_action` | e2e 关闭轮询、用命名剪贴板 | 真实通用剪贴板的读取与 changeCount 节奏未执行 | 人工清单（不碰主人剪贴板是硬约束） |
| 系统截图事件 | `screenshot_source.rs`（截图工具通知、CGWindowList 工具栏检测） | e2e `system_screenshot_events=false` | 通知名、窗口名匹配、屏幕录制权限缺失时的降级未执行 | 人工清单；可把窗口列表匹配抽成纯函数用录制样本测 |
| 模态对话框 | `dialogs.rs`（导入面板、新建命名框） | e2e `interactive=false` 记录文案（错误框真实弹过一次） | 导入面板、命名框的真实模态未执行 | 人工清单 |

## 4. 未覆盖项（e2e/cargo test 无法自动化，列入 [docs/manual-checklist.md](docs/manual-checklist.md)）

真实键鼠（左右键点图标、触发角悬停、外部点击、Esc、真实按键 ⌃⌥Space/⌃⌥Return/⌃⌥V）、真实 ⌘V 与拖放、导入面板、“用此应用打开”、拖到访达、真实废纸篓、窗口最小化与恢复（e2e 本环境降级为发同一通知）、主菜单快捷键在真实前台应用下的生效、真实模态“关于”窗口与 Finder 打开存储目录、真实截图与屏幕录制权限下的工具栏检测、真实管理员授权切换永不睡眠与睡眠唤醒同步、多屏与全屏、与 Swift 版并行运行的快捷键冲突、⌘Q 与 Dock/关机发起的真实退出（经右键菜单项动作的真实退出已由 `scripts/e2e-quit.sh` 自动化，见 3.3）。

## 5. 残留风险

1. **解锁环境下的完整 key 窗口断言未在本次实跑**：本次验收全程锁屏，“吊栏成为 key 窗口”走降级分支（只断言 `canBecomeKeyWindow`）。解锁后的完整断言需主人解锁后跑一次 `accept.sh` 确认（清单第 62 项）。风险：若解锁环境下该断言仍会间歇失败，说明吊栏 `makeKeyWindow` 在非激活状态下确有时序问题，会影响真实 ⌘V、Esc。
2. **e2e 里窗口最小化与成为 key 走降级路径**（发同一条通知，见“吊栏卡片”“打开编辑拖出移出”场景日志）：真实最小化恢复与真实 key 状态只能人工验证。
3. **模态期间事件泵**：已修复（见审查修复记录第 3 条）；真实模态框的 tick 由 e2e“模态期间事件泵”断言，导入面板与新建命名框走同一路径但未单独自动化。
4. **退出请求必须在借用之外发出**：右键“退出”先检查、再经 `app::defer` 在借用释放后请求退出，委托再按退出保护重检（见 3.3）。以后新增会请求退出的动作，不能在 `with_app` 借用内直接调用 `terminate:`，否则会重现 N1 卡死。
5. **muda 0.22 的主菜单**：predefined 项（撤销/剪切/复制/粘贴/全选）沿响应链发标准选择子；吊栏 `DropCanvas` 的 ⌘V 依赖“窗口视图层级先于主菜单处理按键”的 AppKit 行为，e2e 不能合成真实按键验证（清单第 24、11 项）。
6. **e2e 依赖测试快捷键 F13–F19 + ⌃⌥⌘ 未被占用（F17–F19 常驻注册，F13–F16 用于真实试注册），且不能并行跑多个实例**；本机若有其他应用占用会导致“测试快捷键应注册成功”失败。
7. **未实现的原版功能**（编辑器三种视图、截图全局按键监听）见第 3 节，属规格范围外。
8. **跨平台只到 `cargo check`**：Windows/Linux 目标只保证核心可编译，未运行测试。
9. **ad-hoc 签名**：未做 Developer ID 签名与公证，首次运行可能需要在“隐私与安全性”里放行；每次重新构建后，已授予的权限（如屏幕录制）可能需要重新授权。

## 6. 任务单 12：编辑器原生标签页（v1.1）

- 实现要点：每个文档仍是一个 NSWindow，统一 `tabbingIdentifier=local.agentassistant.rs.editor`、`tabbingMode=Preferred`；新窗口经 `addTabbedWindow:ordered:` 合入已有编辑窗口的标签组并 `makeKeyAndOrderFront` 选中；标签栏始终可见（单标签时对 `tabGroup.isTabBarVisible==false` 的窗口调一次 `toggleTabBar:`，并把首窗内容区补回 1000×720）；同一文件再次打开只切到它的标签（原复用路径）。关闭标签走原窗口保护（强制保存、失败阻止）。窗口代理实现 `newWindowForTab:`（标签栏“＋”）入队 `CardAction::NewTab`，现为空实现，任务单 13 接入 `editor::new_tab_requested`。
- 断言口径变化：最小尺寸改断言 `contentMinSize`（标签栏显示后 frame 最小高度会增加标签栏高度，420 变 456），保护强度不变。
- e2e：`打开编辑拖出移出` 场景新增 `tabs_share_one_window_group`（文本、图片、另一文本 → `tabbedWindows` 为 3、选中为最后者；再开第一个 → 数量不变、选中切换；窗口代理响应 `newWindowForTab:`；关闭一个标签后文件与吊栏卡片仍在）与单标签标签栏可见断言（`open_latest_text_and_restore`）。原有的复用、保存、热重载、关闭保护、移出保护断言在标签模式下全部保持。
- 未验证：标签栏上“＋”按钮的真实渲染与真实点击（只断言响应链上有 `newWindowForTab:`）；真实鼠标拖动标签、把标签拖出成新窗口；锁屏/无激活环境下的真实 key 切换（沿用降级通知）。

## 7. 任务单 13：标签栏“＋”新建 Markdown 笔记（v1.1）

- 实现要点：`editor::new_tab_requested` 调核心 `create_document("", "md")`（空名称即默认“未命名”，重名由存储层避让为“未命名 2”…；内容为 MD 模板 `# 便签`；不弹命名框；创建即记访问成为最新），再刷新吊栏并 `open_file` 在同一标签组新标签打开并选中；失败弹错误提示。顺带修复任务 12 遗留缺陷：已关闭的标签窗口会在随后几个事件泵周期里“复活”成幽灵标签（`tabbedWindows` 多出已关闭文档）。修法：`on_will_close` 中把窗口摘出标签组、设 `tabbingMode=Disallowed` 并 `orderOut`。
- 测试：核心 `plus_style_default_markdown_note_avoids_existing_names_without_prompt`（默认命名、依次避让、MD 模板、最新卡片）；e2e 场景 `plus_creates_markdown_note`（在 `打开编辑拖出移出` 内）：向窗口代理发 `newWindowForTab:`，连续两次断言新文件“未命名.md”“未命名 2.md”落盘且为 MD 模板、为吊栏最新、标签组数量各加一且与原标签同组、新标签被选中；`tabs_share_one_window_group` 补充关闭后等 0.3 秒再断言标签数（防幽灵标签）。先红（实现前 e2e 报“应出现 未命名.md 的窗口”）后绿。
- 未验证：标签栏上“＋”按钮的真实渲染与真实点击；`NSApplication sendAction:to:from:` 经完整响应链的路径（本测试直接把同一选择子发给窗口代理）；“不弹命名框”只由代码路径不调用 `prompt_text` 保证（e2e 非交互模式下命名框本就不弹，无法观测）。

## 8. 复审3：四项修复（分支 rust/review3-fixes）

| 提交 | 修复 | 测试 | 修复前失败证据 |
|---|---|---|---|
| `231ff43` 复审3-1 | e2e 测试包改用独立 bundle id `local.agentassistant.rs.e2e`（`AARS_E2E=1 build-app.sh` 用 plutil 写入）；e2e 入口拒绝以正式 id 运行并清空 e2e 自己的偏好域；`accept.sh` 运行前 `defaults delete local.agentassistant.rs.e2e`、并校验包 id | e2e 场景 `偏好域隔离`（首个场景）；`accept.sh` 步骤“e2e 包使用独立 bundle id” | 修复前：`FAIL: 偏好域隔离: e2e 不能以正式版 bundle id local.agentassistant.rs 运行`。变异“不强制显示标签栏”（注释掉 `ensure_tab_bar_visible` 调用，干净的 e2e 域）：`FAIL: 打开编辑拖出移出: 只有一个标签时标签栏应可见，实际 Some(false)`；不变异则 PASS |
| `cd44bb5` 复审3-2 | e2e 经 `E2e::unverified` 输出 `AARS-E2E-UNVERIFIED: <项>｜<原因>`；`scripts/lib-unverified.sh` 收集与判定；`accept.sh` 结尾列出，存在即不通过，`AARS_ALLOW_UNVERIFIED=1` 放行（仍醒目列出） | `scripts/test-unverified-rule.sh`（无项通过 / 有项不通过并列出 / 加开关放行并列出，已纳入 accept）；`AARS_E2E_SIMULATE_UNVERIFIED=1` 可让真实 e2e 产生模拟降级项 | 修复前 lib 不存在，自测 5 项全 `command not found`（退出码 127） |
| `756a899` 复审3-3 | 新标签锚点取 key 窗口所在标签组（否则按文件名最小的编辑窗口所在组）的 `NSWindowTabGroup.windows` 最后一个，追加到末尾 | `open_edit` 内 `new_tabs_append_in_open_order`（连续开 5 个文档）与 `plus_creates_markdown_note` 的“末尾”断言 | 修复前 5 次运行 5 次失败（复现率 5/5），如 `实际 [note.txt, ord4.txt, ord5.txt, ord3.txt, ord2.txt, ord1.txt, p.png]`；“＋”新建 3/3 次失败于 `[note.txt, 未命名.md, p.png]` |
| `a76b583` 复审3-4 | `refresh_shelf` 不再因吊栏收起而跳过 | `plus_creates_markdown_note`：第 1 次吊栏收起、第 2 次吊栏显示时“＋”，均断言吊栏卡片数据立即含最新卡片且排在末尾、卡片条已重建 | 修复前：`“＋”新建后吊栏数据应立即含最新卡片 未命名.md（吊栏收起），实际 []` |

- 未验证项新规则：e2e 里任何因环境降级而没有真实执行的断言，必须经 `E2e::unverified` 以固定前缀行报告；`accept.sh` 汇总并在结尾列出，**存在任何未验证项默认判验收不通过**；已知环境下可设 `AARS_ALLOW_UNVERIFIED=1` 放行，放行时仍逐项列出。当前三个来源：锁屏时“吊栏成为 key 窗口”降级、锁屏或无法取得 key 时“单击打开卡片”、“窗口最小化后再次打开应恢复”（本环境最小化不生效）。
- 实跑（本环境屏幕锁定、最小化不生效）：不加开关连续 3 次，其余 16 步全部通过，仅因未验证项判不通过（每次列出 1–3 项）；加开关 1 次通过并列出 3 项。
- e2e 其他写入途径检查：剪贴板用命名私有剪贴板、废纸篓用内存实现、数据根强制在临时目录、快捷键只注册测试组合；`正式包不含 e2e` 与“冒烟”步骤仍以正式 bundle id 启动正式二进制（不跑 e2e 场景），属于既有行为，未改。

## 9. 任务单 14：单击卡片打开吊栏当前显示的全部文件（v1.2；分支 `rust/t14-open-visible`，基于 `49ec191`）

- 实现要点：核心新增 `ShelfStripLayout::visible_range(total, viewport, offset)`（按卡片中点落在可视区内算可见下标区间，与折叠计数同一规则）与门面 `Assistant::open_file_without_access`（打开但不记访问，`open_file` 复用它再记访问）。外壳 `Shelf::visible_card_names` 用核心区间给出“单击那一刻”的可见卡片；`CardAction::Open`（只来自卡片单击）改走 `editor::open_clicked_with_visible`：按卡片顺序逐个打开，未开的以“不选中”方式追加到标签组末尾（`add_tab(select=false)`，不记访问），已开的原位不动；点中的文件走正常打开（记一次访问），最后选中、置前、成为 key。某个文件失败只提示该文件（沿用 `dialogs::show_error`）；点中的失败时其余照常开并重新展开吊栏。⌃⌥Return、“＋”、截图导入、剪贴板历史快捷键仍走原 `open_file`/`present` 单文件路径。
- 对规格默认约定的取舍：全部采用规格默认（已开的不重排；只有点中的记访问；失败逐个隔离）。补充一个实现细节：组内没有别的窗口时首个追加的窗口必须显示、系统会让它成为 key，为避免它被记访问，给“不选中”追加的标签登记 1 秒静默期，期内成为 key 不记访问（`Editors::quiet`）；之后用户主动切到它仍按原规则记访问。
- 测试：核心 `shelf_policy::visible_range_excludes_cards_folded_at_either_side`、`visible_range_uses_the_card_midpoint_for_partially_scrolled_cards`，`documents::打开但不记访问返回内容且不改变顺序与访问时间`、`打开但不记访问同样校验编码与文件名`。e2e 场景“单击卡片打开吊栏全部可见文件”（`e2e/single_click.rs::run_visible`）：9 张卡、吊栏有折叠，本进程内合成按下/抬起 NSEvent 经 `NSApplication sendEvent:` 单击；① 冷启动：断言真实 NSWindow 标签组成员恰为可见卡片、顺序一致、选中点中项、折叠的 f1 未开、`.access-history.json` 只有点中文件变化；② 预先开着一个：不重复、原位第一、其余追加；③ 含非 UTF-8 文件：点中其余时失败项一条提示、其余照开、失败项访问不变，点中失败项时其余照开；④ 回归：打开最近、“＋”各只开 1 个。既有场景“打开编辑拖出移出”里单击卡片的断言按新规则改为“只补开其余可见文件、不重复”。
- 先红证据：只加 e2e 场景、未实现时：`AgentAssistantRS e2e: FAIL: 单击卡片打开吊栏全部可见文件: 单击 f6.md 后应打开全部可见卡片 ["f3.md", "f4.md", "f5.md", "f6.md", "f7.md", "f8.md", "f9.md"]，实际窗口数 1`；核心测试先因 `visible_range`、`open_file_without_access` 不存在而编译失败。变异检验：去掉静默期判断后 e2e 失败于 `只有点中的 f6.md 应记访问，实际变化 ["f3.md", "f6.md"]`。
- 未验证项：本环境屏幕锁定时，场景内“点中文件成为 key 窗口”降级为 `AARS-E2E-UNVERIFIED`（标签组成员、顺序、选中项、访问记录断言均照常执行，合成点击在锁屏下仍能投递到应用内窗口）；静默期用补发 `NSWindowDidBecomeKeyNotification` 验证，真实 key 切换在解锁环境才完整；既有“单击打开卡片”场景锁屏时仍整体未验证。真实鼠标经窗口服务器点击、标签栏真实渲染需主人实机确认。
- 验收结果（本环境屏幕锁定）：`cargo test` 185 通过 / 0 失败；`zsh rust/scripts/accept.sh` 不加开关连续 3 次，16 步均通过，仅因 4 个未验证项判不通过（退出码 1）：单击打开卡片（锁屏）、吊栏展开后成为 key 窗口（锁屏）、批量打开点中文件成为 key 窗口（锁屏）、窗口最小化后再次打开应恢复（最小化不生效）；加 `AARS_ALLOW_UNVERIFIED=1` 对照 1 次，退出码 0 并列出同样 4 项。

## 10. 任务单 15（复审遗留修复）与 16（⌃⌥Return 打开全部）（分支 `rust/t15-16`，基于 `233838d`）

| 项 | 提交 | 测试 | 先红证据 |
|---|---|---|---|
| 15-1 最小化真实执行 | `b85e405`、`7bc6951` | `open_edit::open_latest_text_and_restore`：请求最小化后按 `isMiniaturized` 状态等待，未生效就重新请求（每次 0.5 秒，最多 5 秒），再断言“再次打开应恢复” | 修前：`AARS-E2E-UNVERIFIED: 窗口最小化后再次打开应恢复｜本环境最小化未生效`（解锁环境也出现）。根因见下 |
| 15-2 锁屏单击按条目降级 | `2e940d9` | `single_click::run` 去掉整体跳过；新增 e2e 钩子 `AARS_E2E_ASSUME_LOCKED=1` | 修前（模拟锁屏）：`AARS-E2E-UNVERIFIED: 单击打开卡片｜屏幕已锁定，窗口服务器不投递点击`，三种单击都没执行；修后第 1 种照常执行并断言，第 2、3 种只在编辑窗口取不到 key 时记未验证 |
| 15-3 漏报的降级路径 | `5811dc7` | `open_edit::became_key_updates_order` 降级时经 `E2e::unverified` 登记 | 修前（模拟锁屏）：只打印“改发 NSWindowDidBecomeKeyNotification”，清单为空；复审 `accept6.log:344` 同样只有这一行 |
| 15-4 accept 开始检测锁屏 | `529eb9f` | `scripts/test-unverified-rule.sh` 新增 5 项（锁定/未锁定判定、提示文案、未锁定不提示、规则不变） | 修前 4 项 `command not found: screen_is_locked / screen_lock_notice`（退出码 127） |
| 15-5 只有点中文件记访问（状态） | `1e5e126` | `single_click::only_user_selection_records_access`（单击路径、⌃⌥Return 路径共用）：应用退到后台并人为延迟 1.5 秒后，系统把随之打开的标签置为 key（发同一条通知）不记访问；在标签栏上合成点击该标签后只记它一次 | 修前：`卡顿 1.5 秒且应用在后台时，系统把随之打开的 f3.md 置为 key 不应记访问，实际变化 ["f3.md"]`。变异：判定恒为假 → “用户点击 f3.md 的标签后应只记它一次访问，实际变化 []”；恒为真 → “只有点中的 f6.md 应记访问，实际变化 [f3.md, f6.md]” |
| 15-6 mouseUp 快照可见清单 | `1e5e126` | `single_click::run_visible` ⑤：翻到最旧一端后同步投递按下/抬起（事件泵其间不运行），随即加入 f10 并刷新吊栏，再执行打开 | 修前：`打开集合应是单击那一刻可见的 [f1..f7]（不受随后的吊栏刷新影响），实际 [f4..f10]` |
| 15-7（可选）偏好域残留与正式二进制隔离 | `6367d4b` | `accept.sh` 结束（含失败）时删除 e2e 与 smoke 两个测试域；“正式包不含 e2e”“冒烟”改用正式包隔离副本（bundle id `local.agentassistant.rs.smoke`，数据根预置只含 ⌃⌥⌘F13/F14/F15 的 settings.json） | 修前两步直接启动 bundle id 为 `local.agentassistant.rs` 的正式包：读写正式版偏好域，并按默认设置试注册 ⌃⌥Space/⌃⌥Return/⌃⌥V |
| 16 核心 | `488da15` | `shelf_cards::default_shown_cards_are_the_newest_seven_old_to_new_regardless_of_shelf_state`、`default_shown_cards_follow_how_many_fit_and_are_empty_without_recent_files` | 修前编译失败：`no method named shelf_default_shown` |
| 16 外壳 | `32455ef` | e2e 场景“⌃⌥Return 打开吊栏默认展示的全部文件”（`e2e/latest_all.rs`，经 `hotkeys::trigger_for_e2e` 走热键同一处理函数）：收起 + 后台 + 按键后加入 f10 仍只开 f3–f9、顺序、选中 f9、只有 f9 记访问、15-5 状态判定；翻到最旧一端仍为默认 7 张；已开 f5 原位不重复；bad.txt 失败隔离；吊栏为空展开吊栏；剪贴板历史快捷键与“＋”仍只开单个 | 修前：`⌃⌥Return 后应打开默认展示的 7 张 [f3..f9]，实际窗口数 1` |

- **最小化根因（核实复审判断）**：属测试时序，不是环境限制。解锁环境探针：`open_latest` 后立即 `miniaturize` 时 `isKeyWindow=false`、`NSApp.isActive=false`、遮挡状态 8192（不含 Visible），请求被 AppKit 静默丢弃，3 秒内也不补做；先等 0.5 秒再请求，0.3 秒内生效（`isActive=true`、遮挡 8194）。锁屏环境探针：等 1 秒后直接请求即生效（`isActive=false`、遮挡 8192）。所以条件不是“上屏/激活”，而是“窗口刚打开时那一次请求会被丢弃”；第一版以“遮挡状态含 Visible”为前提（`b85e405`）在锁屏下永不成立，`7bc6951` 改为按状态重试。
- **“只有点中文件记访问”的新判定**：随批量打开的标签标记为“未经用户选中”；它成为 key 时，只有此刻它是所在标签组的选中标签（用户点标签、键盘切换、关闭相邻标签）才解除标记并记访问。批量打开在事件泵里执行（App 被占用），期间同步的 key 通知直接忽略；没有已开窗口时先建点中项的窗口，其余插在它左侧或追加到右侧（顺序不变），随之打开的标签从不成为可见的选中标签，事后迟到的 key 通知指向未选中窗口，不算。不用 `NSApp.currentEvent`：实测用户点击标签后，成为 key 是在随后的 AppKitDefined 事件里送达的。
- **对规格的取舍**：右键菜单“打开最近访问文件”与 ⌃⌥Return 是同一处理函数，随之改为打开全部；吊栏为空但存储目录里有 3 天前的文件时沿用原行为打开最近的那一个。“截图导入后打开”在现有实现里只展开吊栏、不开窗口，没有单独的回归断言。
- **验收（本轮全程屏幕锁定，`CGSSessionScreenIsLocked=true`）**：`cargo test` 187 通过 / 0 失败 / 1 忽略；e2e 19 个场景全部 ok。`zsh rust/scripts/accept.sh` 不加开关连续 3 次，17 步全部通过，开头均打印锁屏提示，结尾均因 8 个未验证项判不通过（退出码 1）；加 `AARS_ALLOW_UNVERIFIED=1` 对照 1 次退出码 0，列出同样 8 项。8 项全部依赖窗口真实成为 key：吊栏成为 key；窗口成为前台访问顺序更新；单击第 2、3 种（编辑窗口取得 key）；批量打开点中文件成为 key；⌃⌥Return 最新文件成为 key；用户点击标签后记访问（单击、⌃⌥Return 各 1）。最小化在锁屏下已真实执行，不再是未验证项。
- **解锁环境实跑（锁屏前）**：最小化修复后 3/3 通过；单击路径 15-5、15-6 两次通过且无未验证项（标签点击真实成为 key 并记访问）。⌃⌥Return 路径在解锁环境的“最新文件成为 key”“点击标签后记访问”尚未实跑。
- **遗留与风险**：① 锁屏环境下以 `performClose` 关闭一个从未显示过的标签（隐藏标签）后，它会在下一个事件周期重新出现在 `tabbedWindows` 里（`removeWindow`/`Disallowed`/`orderOut` 各种组合都无效，窗口自身 `tabGroup` 已为空），属 AppKit 状态，解锁环境未复现过；真实场景对应“在吊栏上对已作为隐藏标签打开的文件点 ×”，需主人实机看标签栏是否残留。② 单击卡片的快照取自卡片条视图层级（与 `Shelf::visible_card_names` 同一核心规则，两处实现）。③ 运行后 e2e 偏好域只剩空字典文件（cfprefsd 行为），无键残留。④ 解锁环境下请主人实机确认：吊栏翻到较早卡片后单击、⌃⌥Return（含应用在后台时）各一次，标签恰为对应 7 张、选中正确，再展开吊栏只有点中/最新那张移到最右；点击任一随之打开的标签后它才移到最右。

## 11. 任务单 17：自动选中不记访问 + 3 项小问题（分支 `rust/t17`，基于 `fefad2b`）

| 项 | 提交 | 测试 | 先红证据 |
|---|---|---|---|
| 17-1 关闭标签 / 吊栏点 × 后系统自动选中的相邻标签不记访问，用户点击或键盘切换才记 | `a7b8348`、`06c893f` | e2e 新场景“系统自动选中的标签不记访问”（`e2e/auto_select.rs`）：①打开 f1–f4，`performClose` 关闭选中的 f4 → 自动选中的标签不记；点击它（已选中）的标签 → 只记它；②再关一次，键盘切走再切回 → 记；③吊栏点 × 移出正在显示的 f3、收起吊栏 → 自动选中的 f2 不记；点击它的标签 → 只记它 | 修前：`关闭选中的标签后系统自动选中的 f3.md 不应记访问，实际变化 ["f3.md"]`；只跑③：`点 × 移出正在显示的文件后系统自动选中的 f2.md 不应记访问，实际变化 ["f2.md"]` |
| 17-2 点中文件失败 + 应用在后台，迟到的 key 通知不记访问 | `2d313e9` | `single_click::run_visible` ③ 新增 `failed_click_shown_tab_records_nothing`：点中 bad.txt 失败（冷启动）后，应用退到后台、卡顿 1.5 秒再激活，组里显示的 f3 成为 key 不记；点击它的标签才记 | 修前：`点中文件失败、应用在后台：激活后迟到的 key 通知让 f3.md 成为选中窗口不应记访问，实际变化 ["f3.md"]` |
| 17-3 默认展示数量按吊栏实际展开所在屏幕计算 | `fc928d4` | `latest_all` ⑦：`TriggerWatch::inject_screens` 注入主屏 + 左侧宽 800 的窄屏，经触发角让吊栏在窄屏真实展开（可见 4 张），⌃⌥Return 打开的标签恰为这 4 张 | 修前：`⌃⌥Return 应按吊栏实际展开的窄屏打开默认展示的 ["f6.md", "f7.md", "f8.md", "f9.md"]，实际 ["f3.md", …, "f9.md"]` |
| 17-4 e2e / 冒烟偏好域不留文件 | `1ffcfe5` | `accept.sh` 新步骤“测试偏好域运行后不留文件”（`lib-isolation.sh::check_test_domains_clean`，只看 `.e2e` 与 `.smoke` 两个域） | 修前：`测试偏好域清理后仍有残留文件：~/Library/Preferences/local.agentassistant.rs.e2e.plist`（退出码 1） |
| 17-5 规格补记右键菜单打开全部 | `fefad2b`（规格已含） | — | — |

- **“用户主动选中”的判定（基于状态与明确的用户操作，不用时间窗）**：`Editors` 持有 `unselected`（未经用户选中的标签）、`front`（最近已知的选中标签）、`auto_pick_pending`（刚关闭 / 移出了选中标签）。
  - 关闭：`on_should_close` 放行时若该窗口是多标签组的选中标签，登记 `auto_pick_pending`（实测相邻标签成为 key 发生在 `windowWillClose:` 之前，那时窗口已离开标签组）；吊栏 × 在 `remove_file` 关窗前同样登记。随后第一个成为 key 的编辑窗口——或 key 一直没来时（吊栏是 key、锁屏、事件泵内关窗导致通知被忽略）下个事件泵周期组里的选中标签——标为未经用户选中，不记访问。
  - 成为 key：不是组里选中标签的（迟到通知指向隐藏标签）不记；未经用户选中的标签若本来就是 `front`（应用重新激活、吊栏收起）不记；从另一个仍开着的标签切换过来（点击标签、键盘切换）解除标记并记访问。
  - 点击标签：编辑窗口改为 NSWindow 子类，`sendEvent:` 命中 `NSTabButton`（不含其上的关闭按钮）时，事件处理后组里的选中标签若未经用户选中，解除并记访问——这覆盖“点击已选中标签不再发 key 通知”的情况，也不依赖窗口真正成为 key（锁屏下同样成立）。
  - 键盘切换：与系统自动选中的区别在状态上——键盘切换前的选中标签仍开着，自动选中前的选中标签已关闭（已登记 `auto_pick_pending`），所以二者可以区分，键盘切换按用户选中处理。**局限**：本应用没有“窗口”菜单，实测合成的 ⌃Tab 按键不会切换标签（e2e 输出“键盘切换标签经 selectNextTab:/selectPreviousTab: 动作（合成 ⌃Tab 未切换标签）”），e2e 改发键盘快捷键对应的 `selectNextTab:` / `selectPreviousTab:` 动作；真机上 ⌃Tab、⌘⇧] 是否能切换标签需主人确认，若不能，属菜单缺失，另开任务。
  - 本应用明确打开 / 选中（`present`、`reuse_window`、批量打开成功）调用 `set_front`；点中项失败时把组里显示的标签记为 `front`（17-2）。
- **“实际展开所在屏幕”的取舍**：吊栏正展开时按当前面板宽度；收起时按最近一次实际展开的位置；从未展开过才按主屏（`show_shelf` 的默认屏幕）。
- **解锁环境首次实跑发现的既有问题**：基线 e2e 在解锁环境失败于 `⌃⌥Return…：只有最新的 f9.md 应记访问（已开的 f5.md 也不变），实际变化 ["f5.md", "f9.md"]`。加日志定位为测试时序：场景③预先 `open_file(f5)` 后立即重排访问顺序并取基线，f5 被明确打开引起的激活与 key 通知稍后才到、记下 f5 访问（这次记访问本身正确）。修正为先等 f5 成为 key 再布置（随 `a7b8348` 提交）。
- **其他改动**：e2e 支持 `AARS_E2E_ONLY=<场景名片段>` 只跑部分场景（开发用，验收不设）；`only_user_selection_records_access` 去掉按 key 降级分支（`06c893f`），锁屏下“用户点击标签后记访问”也照常断言。
- **验收（本轮屏幕未锁定，`CGSSessionScreenIsLocked` 不存在）**：`zsh rust/scripts/accept.sh` 不加开关连续 3 次，18 步全部通过、0 个未验证项、退出码 0；`cargo test` 187 通过 / 0 失败 / 1 忽略；e2e 20 个场景全部 ok。另以 `AARS_E2E_ASSUME_LOCKED=1` 跑 e2e 1 次：PASS，降级为 5 个未验证项（吊栏成为 key、窗口成为前台访问顺序、批量打开点中成为 key、⌃⌥Return 最新成为 key、键盘切回自动选中标签后记访问），“用户点击标签后记访问”已不在其中。
- **运行后检查**：只剩主人的正式版进程（`/Applications/AgentAssistant2.app`），无测试进程残留；`~/Library/Preferences` 下无 `local.agentassistant.rs.e2e.plist` 与 `.smoke.plist`；未读写正式版偏好域。
- **需主人实机确认**：① 打开几个标签，⌘W 关掉当前标签后展开吊栏，相邻文件不应移到最右；再点一下该标签，它才移到最右。② 在吊栏对正在显示的文件点 ×，同上。③ ⌃Tab / ⌘⇧] 能否切换编辑标签（见上“局限”）。④ 双显示器：在较窄的副屏经触发角展开吊栏后按 ⌃⌥Return，打开的应是副屏上默认展示的那几张。

## 12. 任务单 18：编辑窗口内只认鼠标点击标签记访问 + 验收开关与两处测试缺口（分支 `rust/t18`，基于 `c503d86`）

| 项 | 提交 | 测试 | 先红证据 |
|---|---|---|---|
| 18-1 只有鼠标点击标签记访问（含点击已选中的标签）；键盘切换、拖动、重新激活、点进编辑区都不记；自动保存照常记 | `16c5401` | e2e 新场景“编辑窗口内只认鼠标点击标签记访问”（`e2e/click_only.rs`）：点击已选中标签、点击另一标签、合成 ⌃⇧Tab/⌃Tab、菜单动作 `selectPreviousTab:`/`selectNextTab:`、拖动标签 260 点（标签真实换位）后抬起、拖动后再点击、应用退到后台再激活、吊栏是 key 时点进编辑区、编辑后自动保存；`open_edit` 旧断言改为 `became_key_keeps_order_until_tab_click` | 旧实现 + 新测试逐项（临时副本，每步独立执行）：`鼠标点击已选中的 f4.md 标签：访问记录应只变化 ["f4.md"]，实际变化 []`；`selectPreviousTab: 从 f2.md 切到 f1.md：…应只变化 []，实际变化 ["f1.md"]`；`应用重新激活、f1.md 重新成为 key：…实际变化 ["f1.md"]`；`点进 f1.md 的编辑区使窗口成为 key：…实际变化 ["f1.md"]`。拖动：点击记访问已实现、未区分拖动时 `拖动 f1.md 的标签：访问记录应只变化 []，实际变化 ["f1.md"]`。旧规则断言 `窗口成为前台后访问顺序应更新` 在新实现下失败，按规格改写 |
| 18-2 `accept.sh` 不受开发开关影响 | `6c99186` | `test-unverified-rule.sh` 新增 9 项：无开关放行；`AARS_ALLOW_UNVERIFIED` 不算开发开关；`AARS_E2E_ONLY`/`AARS_E2E_ASSUME_LOCKED`/`AARS_E2E_SIMULATE_UNVERIFIED`/`AARS_E2E` 各判失败；列出开关名；`accept.sh` 在第一个检查之前调用；带 `AARS_E2E_ONLY` 真实运行 `accept.sh` 立即失败且不进入任何检查 | 修前 8 项失败：`command not found: reject_dev_switches`（退出码 127），以及“accept.sh 应在第一个检查之前调用 reject_dev_switches” |
| 18-3 关闭后一直没有 key 通知的路径 | `f040933` | `auto_select` ④：吊栏是 key 时关闭选中标签，不补发通知、只推进事件泵 0.6 秒；自动选中的标签不记；之后点击另一个标签只记它，再点击自动选中的标签只记它 | 旧实现上为红：`用户点击 f1.md 的标签后应只记它一次访问，实际变化 ["f1.md", "f3.md"]`（旧实现在按下时就给此前自动选中的 f3 记了访问） |
| 18-4 键盘切换不静默替换 | `16c5401` | 删除 `auto_select` 中“合成 ⌃Tab 未生效就改发 `selectNextTab:`”的路径；`click_only` 合成按键未切换标签时登记未验证项，菜单动作路径作为单独一项断言 | 修前 `accept8b.log:370` 只打印“键盘切换标签经 selectNextTab:/selectPreviousTab: 动作（合成 ⌃Tab 未切换标签）”，不计未验证 |

- **点击与拖动的区分**：编辑窗口 `sendEvent:` 在标签（`NSTabButton`）上按下时记下按下位置；收到 `LeftMouseDragged` 且离按下位置超过 4 点（`CLICK_SLOP`）即作废；`LeftMouseUp` 时仍有记录、且抬起位置在 4 点以内才算点击，父类处理完后给组里的选中标签记访问。拖动若被 AppKit 跟踪循环接管、抬起事件不经过窗口，也不算点击。不用时间窗。实测（本进程合成事件）：点击时按下、抬起都经过窗口 `sendEvent:`；合成拖动 260 点使标签真实换位（`["f1.md","f2.md",…]` → `["f2.md","f1.md",…]`）。
- **与旧规则冲突处的处理**：原版及 v1.2 沿用的“窗口成为前台（key）即记访问”整体删除（窗口代理不再实现 `windowDidBecomeKey:`），随之删除任务单 15/17 的 `unselected`/`front`/`auto_pick_pending` 状态与事件泵兜底；批量打开、自动选中不再需要专门判定（它们本来就不会产生“鼠标点击标签”）。`open_edit` 中“窗口成为前台后访问顺序应更新”改为“成为前台顺序不变、点击它的标签才成为最新”。任务单 18-3 要求的“去掉兜底的变异被抓住”：兜底在 v1.5 下已不存在，改以 ④ 覆盖同一风险（关闭后的遗留状态不得吞掉之后的用户点击），且 ④ 在旧实现上为红。
- **验收（本轮屏幕未锁定，3 次运行前 `ioreg` 均无 `CGSSessionScreenIsLocked`）**：`zsh rust/scripts/accept.sh` 不加任何开关连续 3 次，18 步全部通过，`cargo test` 187 通过 / 0 失败 / 1 忽略，e2e 21 个场景全部 ok；3 次均因 1 个未验证项判不通过（退出码 1）：`键盘 ⌃Tab / ⌃⇧Tab 切换标签不记访问（真实键盘路径）｜合成 ⌃⇧Tab 按键没有切换标签（本应用没有“窗口”菜单）`。没有使用 `AARS_ALLOW_UNVERIFIED`。
- **运行后检查**：`pgrep` 只剩主人的正式版进程 `/Applications/AgentAssistant2.app`；`~/Library/Preferences` 下无 `local.agentassistant.rs.e2e.plist`、`.smoke.plist`；未读写正式版偏好域。
- **需主人实机确认**：① 用鼠标点一下当前标签、点另一个标签：被点的文件在吊栏移到最右；② 拖动一个标签换位置：吊栏顺序不变；③ 在编辑区里点一下、⌘Tab 切走再切回：吊栏顺序不变；④ ⌃Tab / ⌘⇧] 能否切换标签（预计不能，因为没有“窗口”菜单；若需要，另开任务补菜单，补上后切换也不应改变吊栏顺序）；⑤ 真实触控板“轻点”与轻微手抖（移动不超过 4 点）应算点击。

## 13. 真机缺陷：打开标签页后中文输入法跳字，英文不会（分支 `rust/ime-fix`，基于 `7c17721`）

| 项 | 提交 | 测试 | 先红证据 |
|---|---|---|---|
| 组字期间不自动保存、不热重载 | `bfd4df4` | e2e 新场景“中文输入法组字期间不跳字”（`e2e/ime.rs`）：三个文件开成同一标签组，在选中的标签里先逐字 `insertText` 键入英文 `abc`（对照），再用 `setMarkedText:selectedRange:replacementRange:` 逐字母组 `nihao`、停顿 1 秒（防抖保存与热重载都到期）后 `insertText` 上屏“你好”；紧接着组 `shijie`（上一段上屏的防抖保存在组字期间到期），同时外部改写另一个标签的文件；最后组 `xx` 停顿后放弃（清空标记文本 + `unmarkText`）。每步断言标记文本仍在、光标在末尾、磁盘不含未上屏拼音；结束断言窗口与磁盘均为 `开头abc你好世界`，另一标签照常热重载 | 修前（`7c17721` 代码 + 新测试）连续 2 次：`组字“nih”后应保留标记文本、光标在末尾：期望 "开头abcnih"，实际 "开头abc" 光标 5 标记 false`；英文对照两次都通过 |

- **根因（取证：真实应用内探针 + 变异实验）**：`setMarkedText:` 改变文本但不发 `textDidChange`（探针输出：组字期间 `dirty=Some(false)`），窗口仍算“无改动”。
  1. 热重载（`7c17721` 的 `editor/mod.rs:598-616`）每 0.5 秒比较窗口文本与磁盘；窗口文本含未上屏拼音，与磁盘不同，`mod.rs:613` 调 `setString` 用磁盘内容覆盖：标记文本被冲掉、光标跳回（探针：`mark nih: text="开头" sel=(2,0) marked=false`）。
  2. 若组字前刚上屏过（窗口有改动），防抖保存（`mod.rs:592-596` → `flush` `mod.rs:133-153`）在组字期间到期，把半截拼音写入磁盘并清除改动标记；随后热重载把这段拼音当正文写回窗口，再上屏就成了 `开头你好shi世界`（探针原样输出）。
  3. 英文每个字符都经 `insertText` 触发 `textDidChange`，窗口一直“有改动”、保存的就是窗口文本，热重载不会动它，所以不受影响。与标签页数量无关：单窗口探针同样复现（标签页模式只是主人发现它的场景）。
  - 变异实验：只加“组字时跳过热重载”，测试改为红在 `组字“shi”：磁盘不应含未上屏的拼音，实际 "开头abc你好shi"`（2 次），证实第 2 条独立成立；两条都修后连续 3 次单场景通过。
- **修复**：`EditorWindow::composing()`（文本视图 `hasMarkedText`）为真时，事件泵的防抖保存顺延一个周期（`SAVE_DEBOUNCE`），热重载跳过该窗口；组字结束（上屏触发 `textDidChange`，或放弃）后照常保存与重载。关闭窗口、移出、退出的强制保存不变（关闭与移出前已有 `makeFirstResponder(None)` 结束组字）。
- **与“打开编辑拖出移出”偶发失败“窗口应载入文件全文”的关系：不同源（推断，有直接观测）**。本轮调试中多次观测到：e2e 打开编辑窗口会激活本应用并让窗口成为 key，键盘前的人此刻打的字经真实输入法进入测试窗口（实测窗口文本多出“您”“那个”“额”、空格），每次前一行都是 `TSM AdjustCapsLockLEDForKeyTransitionHandling` 日志——与那次偶发失败的现象一致。它是测试环境被真实按键污染，不是本缺陷的保存/重载逻辑。本场景在打开标签后先 `settle_inactive` 退到后台再模拟组字，避免被污染；其他场景仍可能受影响（未改，见残留风险）。
- **验收（屏幕未锁定）**：`zsh rust/scripts/accept.sh` 不设任何 `AARS_E2E*`、不加放行开关，连续 3 次：18 步全部通过，`cargo test` 187 通过 / 0 失败 / 1 忽略，e2e 22 个场景全部 ok（含新场景）；3 次均因既有的 1 个未验证项判不通过（退出码 1）：`键盘 ⌃Tab / ⌃⇧Tab 切换标签不记访问（真实键盘路径）｜合成 ⌃⇧Tab 按键没有切换标签`（与第 12 节相同，非本次引入）。
- **运行后检查**：只剩主人的正式版进程 `/Applications/AgentAssistant2.app`；`~/Library/Preferences` 下无 `.e2e`、`.smoke` 偏好文件；未读写正式版偏好域。
- **未验证 / 残留风险**：① 输入法由本进程直接调用 `NSTextInputClient` 方法模拟，未经真实输入法（搜狗、系统拼音等）与真实按键；为避免真实按键污染，模拟组字时本应用在后台、窗口不是 key。② 退出时 `flush_all` 若恰逢组字仍会把拼音一并保存（未改，属强制保存）。③ e2e 整体耗时 82–84 秒，距程序内看门狗 90 秒只剩约 6 秒（新场景约增加 8 秒），机器繁忙时可能触发“超时（90 秒）”。④ 其他 e2e 场景的编辑窗口仍可能被键盘前的真实输入污染。
- **需主人实机确认**：用常用中文输入法，在打开了多个标签的编辑窗口里：① 输入拼音后停顿 1 秒以上再选词，拼音不消失、光标不跳；② 连续上屏几段后马上接着打拼音，不出现残留的拼音字母；③ 打一半拼音按 Esc 放弃，不留字母；④ 英文输入照旧。

## 14. 真机缺陷（续）：经吊栏卡片打开后中文输入法候选一闪即逝、不上屏，英文正常（分支 `rust/ime-fix2`，基于 `20b643b`）

| 项 | 提交 | 测试 | 先红证据 |
|---|---|---|---|
| 批量打开先收起吊栏、激活应用，再让编辑窗口成为 key | `92fe613` | e2e 新场景“经吊栏卡片打开后真实输入法组字上屏”（`e2e/ime_focus.rs`）：按键只在本进程内构造（`CGEvent` 包成 `NSEvent`，`postEvent` 进本应用事件队列，不投递到系统事件流），经 `sendEvent:` → `interpretKeyEvents` → `NSTextInputContext` → 当前真实输入法。先对照（应用在后台、无吊栏时直接打开，打 `ni` 应出现标记文本；不组字则登记未验证项）；再在应用后台时经触发角展开吊栏（吊栏成为 key），以单击卡片的同一动作批量打开三个文件，打 `nihao` 应有标记文本，按空格应上屏汉字、不留拼音 | 修前（把修复两行去掉，`diff` 确认变异生效）连续 2 次：`文本里应有输入法的标记文本，实际 "开头" 标记 false`（输入源 `com.bytedance.inputmethod.doubaoime.pinyin`）；对照步骤两次都组字成功 |
| 输入诊断追踪 `--trace-input <日志文件>`（默认关闭） | `92fe613` | e2e 新场景“输入诊断追踪”（`e2e/trace.rs`）：开启后日志含表头、`ime.setMarkedText "ni"`、`ime.insertText "你"`、`editor.textDidChange`、`editor.save`、`poll`、`window.become-key`，每行带时间戳，关闭后不再增长；accept 新步骤“正式包输入追踪（--trace-input）”：正式包隔离副本带参数启动，日志有表头与轮询行 | 变异（不给文本视图换追踪子类）后场景红在 `追踪日志应含 " ime.setMarkedText \"ni\""` |

- **复现方式（真实输入法路径）**：当前输入源为字节跳动豆包输入法（`com.bytedance.inputmethod.doubaoime.pinyin`，只读查询，未切换）。用 `NSEvent keyEventWithType:` 直接构造的事件，输入法不组字（被当作英文直接插入）；改用 `CGEventCreateKeyboardEvent` 构造再 `eventWithCGEvent:` 包装后，豆包正常组字（标记文本 `ni'hao`，空格上屏“你好”）。临时探针在 e2e 包内逐个触发周期性 / 事件性动作并用追踪日志取证（探针已删除）。
- **根因（取证：追踪日志 + 变异实验）**：吊栏是非激活面板，`present()` 里 `makeKeyWindow` 后本应用**未激活却持有键盘焦点**。单击卡片走 `open_batch`：没有已开编辑窗口时，先建点中项窗口并 `makeKeyAndOrderFront`，此时吊栏还是 key、应用未激活，编辑窗口**在应用激活之前就成为 key**；随后（`7c17721` 起的 `editor/mod.rs` `open_batch` 末尾）才收起吊栏、激活应用。日志：`window.become-key 编辑窗口`（应用未激活）→ `shelf.hide` → `app.activate`，**没有 `ctx.activate`**；之后每个按键 `ctx.handleEvent handled=true`，但输入法再也不调 `setMarkedText` / `insertText`，文本不变。经吊栏打开 3/3 复现，修后同一探针 `become-key` 与 `app.activate` 同时发生并出现 `ctx.activate`，组字上屏正常。英文不经组字（豆包英文模式或真实键盘下直接插入），所以不受影响；与打开后的时间无关，直到窗口失去再取得 key 才恢复。
  - 单个打开（`present` / `reuse_window`）本来就先收起吊栏再激活，不受影响；⌃⌥Return / 右键“打开最近访问文件”在吊栏展开时同样走 `open_batch`，一并修复。
- **修复**：`open_batch` 开头先 `shelf.hide()` 与激活应用，再建窗口、置前；收起后窗口要等应用激活时才成为 key，输入上下文随之激活。打开失败仍按原逻辑重新展开吊栏。
- **另一个已证实的诱因（未改，需主人决定）**：组字期间吊栏展开（触发角进入、⌃⌥Space、点菜单栏图标）时 `present()` 的 `makeKeyWindow` 抢走 key，日志 `window.resign-key 编辑窗口` → `ctx.deactivate` → 输入法 `setMarkedText ""`，拼音被丢弃；吊栏收起后没有任何窗口是 key（`poll key=-`），之后的按键无处可去，需点一下编辑窗口。规格要求吊栏展开即成为 key（接收 ⌘V、Esc），改动属规格取舍，本轮不改。
- **已排除（组字期间真实发生，标记文本与光标均保持，日志无 `setString` / `discardMarkedText` / key 变化）**：防抖保存（顺延，`editor.save-postponed`）、热重载（跳过）、另一个标签文件被外部改写后热重载、上屏后 0.35 秒内接着组字、右键菜单重建与托盘提示更新、永不睡眠刷新与 5 秒同步、剪贴板写入后的 `request_reload` 与刷新吊栏、经真实轮询路径的剪贴板变化（命名剪贴板，6 秒内 4 次）、`setDocumentEdited` 切换、对已开窗口的再次打开（`reuse_window`）、本地按键监视（`monitor.keyDown consumed=false`）。另在 `NSApp.run` 主循环、真实鼠标采样、系统截图事件开启的生产式配置下连续三轮组字上屏均正常。核实：豆包组字时 `hasMarkedText` 为真；`setMarkedText` 不触发 `textDidChange`，上屏 `insertText` 触发；组字期间未出现 `editor.textDidChange.dropped`（App 被占用而丢失的改动通知）。
- **验收（屏幕未锁定，环境无 `AARS_E2E*`）**：`zsh rust/scripts/accept.sh` 连续 3 次：19 步全部通过（含新增“正式包输入追踪（--trace-input）”与“正式包不含 e2e”），`cargo test` 187 通过 / 0 失败 / 1 忽略，e2e 24 个场景全部 ok（含两个新场景，真实输入法路径未降级），e2e 耗时 88 / 87 / 89 秒；3 次均因既有的 1 个未验证项判不通过（退出码 1）：`键盘 ⌃Tab / ⌃⇧Tab 切换标签不记访问（真实键盘路径）｜合成 ⌃⇧Tab 按键没有切换标签`（与第 12、13 节相同，非本次引入）。
- **运行后检查**：只剩主人的正式版进程 `/Applications/AgentAssistant2.app`；`~/Library/Preferences` 下无 `.e2e`、`.smoke` 偏好文件；未读写正式版偏好域，未切换输入源。
- **未验证 / 残留风险**：① 新场景依赖当前输入源对合成按键组字（中文输入法、中文模式）；否则登记未验证项，不静默通过。② 新场景需要本应用短暂成为前台（约 3 秒），键盘前的人此时打字会进入测试窗口并可能让场景失败（与第 13 节残留风险 ④ 同源）；反过来，e2e 运行期间主人正在用的编辑窗口会失去 key，豆包会丢弃正在组的拼音——在开发机上跑 e2e 时主人可能把它误认为本缺陷。③ 主人的正式版与 e2e 包的差异（bundle id、真实快捷键、真实剪贴板、真实数据）未能在 e2e 内覆盖；若修后仍复现，请用 `--trace-input` 取日志。④ e2e 整体耗时约 88 秒（看门狗 150 秒）。
- **需主人实机确认**：退出正在运行的版本，装本分支构建后：① 展开吊栏、单击卡片打开文件（含一次打开多个标签），直接用豆包打拼音选词，应正常上屏；② ⌃⌥Return 打开后同样能打中文；③ 若仍不上屏，按 README“输入诊断追踪”从终端带 `--trace-input ~/Desktop/aars-input.log` 启动、复现一次后把日志交给开发者。

## 15. 任务单 19：吊栏展开不打断编辑窗口的输入法组字，收起后归还键盘焦点（v1.6；分支 `rust/t19`，基于 `d246523`）

| 项 | 提交 | 测试 | 先红证据 |
|---|---|---|---|
| 19-1 组字时展开吊栏不抢焦点（触发角、吊栏快捷键处理函数、菜单栏图标处理函数） | `7dc42f2` | e2e 新场景“组字时展开吊栏不抢焦点”（`e2e/shelf_focus.rs::run_composing`）：编辑窗口为前台 key，经真实输入法路径（沿用 `ime_focus.rs`：本进程内 `CGEvent` 包成 `NSEvent` 投进本应用事件队列）打 `ni` 组字，再经三种入口逐一展开吊栏：断言吊栏可见但不是 key、编辑窗口仍是 key、标记文本保留；继续打 `hao` + 空格应上屏汉字、不留拼音；收起后编辑窗口仍是 key | 修前：`组字时经触发角展开吊栏：吊栏不应成为 key、编辑窗口应仍是 key，实际吊栏 key true 编辑窗口 key false` |
| 19-2 吊栏从 key 状态收起后把 key 还给编辑窗口（自动收起、Esc、外部点击） | `79e4956` | e2e 新场景“吊栏收起后把键盘焦点还给编辑窗口”（`run_return`）：编辑窗口为前台 key、未组字，经快捷键处理函数展开（吊栏应成为 key），再分别经自动收起（受控时钟推进 3.1 秒后采样）、Esc（`handle_key_down`）、外部点击（`handle_click(Other)`）收起：编辑窗口应重新成为 key，随后合成按键应进入文本（文本变化或出现标记文本） | 修前三种方式各单独运行一次（临时只保留一种）：`吊栏经自动收起收起后，编辑窗口应重新成为 key，实际 key false`；Esc、外部点击同样文案 |
| 19-3 展开前焦点在其他应用时收起不激活本应用（回归） | `7822807` | e2e 新场景“焦点在其他应用时吊栏收起不激活本应用”（`run_background`）：编辑窗口开着、本应用退到后台，展开吊栏（应成为 key）后三种方式收起，用 `activation_mark` / `activated_since` 断言未激活、编辑窗口未成为 key | 回归断言，修前即通过；变异（无前台条件、收起时 `activateIgnoringOtherApps` 并让编辑窗口成为 key）下为红：`焦点在其他应用时吊栏经自动收起收起，不应激活本应用` |
| 19-4 未被组字抑制时 ⌘V、Esc 行为不变 | — | 既有断言（骨架“吊栏展开后应成为 key 窗口”、触发角场景 Esc / 外部点击、添加文件 ⌘V 等）3 次验收均通过 | — |
| 19-5 环境不允许时登记未验证项 | 同 19-1/19-2/19-3 | 屏幕锁定、编辑窗口无法成为前台 key、当前输入源对合成按键不组字时，以 `AARS-E2E-UNVERIFIED` 登记，不计通过 | — |

- **判定方式（`app/actions.rs`）**：展开吊栏统一经 `present_shelf`（快捷键、菜单栏图标、触发角共用）。`Editors::key_editor` 取 `NSApp.keyWindow`，仅当它是某个编辑 / 预览窗口且 `isKeyWindow` 为真时算“本应用持有键盘焦点的编辑窗口”，其文本视图 `hasMarkedText` 即“正在组字”；此时吊栏 `orderFrontRegardless` 但不 `makeKeyWindow`。该窗口（不论是否组字）记在吊栏上（已展开时再次展开不覆盖）。
- **归还方式**：`hide_shelf`（自动收起、Esc、外部点击、快捷键、菜单栏图标、右键菜单前收起）调用 `Shelf::hide_returning_key`：仅当吊栏收起前是 key 时交回记下的窗口；该窗口仍在编辑窗口表中、可见（未关闭、未最小化），且本应用仍是系统前台应用（`NSRunningApplication.currentApplication.isActive`，不用 `NSApplication.isActive`）时 `makeKeyWindow`，不调用任何激活接口。打开文件的路径（`editor` 内 `shelf.hide()`）不归还，随后由打开流程让目标窗口成为 key（不影响第 14 节的修复顺序）。追踪日志新增 `shelf.present keep-key(composing)`、`shelf.hide return-key=…`、`shelf.return-key open=… frontmost=…`。
- **验收（屏幕未锁定，环境无 `AARS_E2E*`）**：`zsh rust/scripts/accept.sh` 连续 3 次：19 步全部通过，`cargo test` 187 通过 / 0 失败 / 1 忽略，e2e 27 个场景全部 ok（含 3 个新场景，真实输入法路径未降级，输入源 `com.bytedance.inputmethod.doubaoime.pinyin`），e2e 耗时 96 / 97 / 98 秒（看门狗 150 秒）；3 次均因既有的 1 个未验证项判不通过（退出码 1）：`键盘 ⌃Tab / ⌃⇧Tab 切换标签不记访问（真实键盘路径）`（与第 12–14 节相同，非本次引入）。开发中单场景运行曾有 1 次登记“当前输入源对合成按键不组字”（未静默通过，随后复跑 3 次均真实组字）。
- **运行后检查**：只剩主人的正式版进程 `/Applications/AgentAssistant2.app`；`~/Library/Preferences` 下无 `.e2e`、`.smoke` 偏好文件；未读写正式版偏好域，未切换输入源，未注册真实组合（快捷键、菜单栏图标经 e2e 专用触发入口 `hotkeys::trigger_for_e2e`、新增的 `tray::left_click_for_e2e` 调用同一处理函数）。
- **未验证 / 残留风险**：① 真实按 ⌃⌥Space、真实点击菜单栏图标时，按下本身是否会让输入法提前结束组字（系统层行为，e2e 只调用处理函数）；② 真实外部点击、真实 Esc 走监视回调（e2e 注入指针期间监视回调忽略真实事件，直接调用同一处理函数）；③ 组字抑制期间用户用鼠标点进吊栏，吊栏会按 AppKit 规则成为 key（拼音随之结束），收起后照常归还——未自动化；④ 新场景每个约需本应用前台 2–4 秒，键盘前的人此时打字会进入测试窗口（与第 13、14 节同源）。
- **需主人实机确认**：装本分支构建后，在编辑窗口里用豆包打拼音（不选词）时：① 鼠标移到触发角、按 ⌃⌥Space、点菜单栏图标各一次：吊栏出现、拼音不消失，继续打字、选词能上屏；此次展开里 ⌘V、Esc 对吊栏无效属预期；② 不组字时展开吊栏，再分别等它自动收起、按 Esc、点吊栏外的空白处：收起后直接打字即进入编辑窗口，不用再点一下；③ 焦点在其他应用（如浏览器）时展开再收起吊栏：本应用不跳到前台，浏览器仍能直接打字。
