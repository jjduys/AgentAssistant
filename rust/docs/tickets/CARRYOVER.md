# 前序任务交接注意事项（实现者开工前必读）

按完成顺序追加。每条写明来源任务和影响到的任务。

## 来自 02（托管文件存储与吊栏卡片）

- [03/04/08] `TriggerCorner` 在核心的吊栏策略模块里（含 `title()`、`ALL`），尚未加 serde；08 做设置时直接复用并补序列化（原始值如 `topLeft`），05 用其 `contains` 做触发几何。
- [04 及以后] 记录访问一律复用门面方法 `record_access_at(name, at)`，不要另起同名方法。
- [03/04] `Store` 已有 `import_file`、`create`、`save_text`、`create_pasted_text`，但没有门面方法，也没做 `create_pasted_image` 和移出（回收站）；03、04 在各自的门面文件里包一层，时间从时钟接口取。
- [03] 吊栏右侧“＋”添加按钮未做，布局已预留 40 点宽。
- [04] 卡片目前是普通 NSView；改成可点击、可拖出、带 × 的自定义视图时，保留 `Card::new` 的签名和 e2e 用到的查询方法。
- [全部] 无访问记录时同一时刻创建的文件顺序不定，测试断言集合而非顺序。

## 来自 06（永不睡眠）

- [10] 状态行 tooltip 未显示（muda 0.22 无接口），核心已有 `sleep_status_tooltip()`。
- [全部] e2e 的“点击菜单”是直接调用动作函数；菜单只在显示特征变化时重建。

## 来自 05（触发角与自动收起）

- [03] 弹出吊栏“＋”菜单前后调用 `app.trigger.set_block(TriggerBlock::AddMenu, true/false)`。
- [03/04] 拖入、拖出开始/结束时调用 `app.assistant.set_dragging(bool)`（拖拽中不自动收起）。
- [08/10] 设置窗口、关于窗口显示/关闭时调用 `set_block(TriggerBlock::Settings/About, ..)`；`TriggerBlock::About` 目前带 `#[allow(dead_code)]`，10 接线后去掉。
- [08] 触发角改变时调用门面已有的 `set_trigger_corner`。
- [全部/10] e2e 总时长已约 36 秒（触发场景真实等待 3 秒倒计时），看门狗上限 90 秒；新增场景避免真实长等待，10 视情况把收起时钟改为可注入时间以压缩 e2e。
- [全部] 外部点击、Esc 在 e2e 中是直接调用处理函数，未合成系统事件；真实点击列入人工清单。

## 来自 04（打开、编辑、拖出与移出）

- [07] 门面 `remove_file` 移出剪贴板历史文件时需同时清空其隐藏记录，已在方法注释处留位，由 07 追加。剪贴板“来源提示”用的当前编辑文件路径：编辑窗口已设 `representedURL`。
- [10] 退出保护可直接用 `Editors::flush_all(&mut assistant)`（失败提示“有文件保存失败，已取消退出。”由 10 负责）。
- [03/07] 门面新增 `open_file`/`open_latest_file`/`save_text`/`reload_text`/`touch_file`/`remove_file`，`OpenTarget` 从 `assistant::OpenTarget` 导出。⌃⌥Return 对应 `HotkeyRole::Latest`（e2e 为 F18）。
- [全部] 卡片点击/×/拖出被接收经 `editor::push_card_action` 入队，事件泵执行；e2e 里改文字必须在 `e.app` 闭包外（窗口代理回调走 `with_app`，闭包内会重入丢失），且 `wait_until` 闭包内不能再调 `e.app`。
- [全部] e2e 回收站为内存实现；真实 `FinderTrash` 有 `#[ignore]` 手动测试。本环境无法激活应用：窗口最小化与成为 key 在 e2e 里有降级路径（发同一条通知），真实最小化恢复、真实拖到访达列入人工清单。
## 来自 03（添加文件）

- [04 已处理] 新建文档后现在会打开编辑窗口（`add_files::create_document` 对返回文件名调用 `editor::open_file`）。
- [04/05] 吊栏内容视图已换成 `shelf/drop_canvas.rs` 的 `DropCanvas`（拖入与 ⌘V）；展开时面板 `makeKeyWindow`（不激活应用）以接收 ⌘V。
- [全部] 时钟接口新增 `utc_offset_secs`（默认 0），外壳 `LocalClock` 用系统时区；`FakeClock::set_utc_offset_secs` 可控。
- [全部] e2e 的粘贴/拖入用命名剪贴板，不碰通用剪贴板；真实 ⌘V、真实拖放、导入面板、真实“用此应用打开”列入人工清单。
- [全部] 多个工作区并行跑 `--e2e` 会抢测试快捷键导致“测试用吊栏快捷键应注册成功”失败，需错开运行。

## 来自 e2e 稳定性诊断（骨架激活断言、触发角偶发失败）

- [全部] 判断“是否激活本应用”用 `E2e::activation_mark` + `activated_since`（系统前台应用 + 激活通知），不要用 `NSApplication.isActive`：吊栏面板成为 key 窗口（接收 ⌘V、Esc 所需）时它也报 true，但系统前台应用不变。
- [全部] e2e 时钟是 `testing::ControlledClock`：需要等待核心计时（自动收起 3 秒、吊栏 2 秒刷新）时用 `freeze_clock` / `advance_clock` 推进并直接调用事件泵钩子，场景结束前 `resume_clock`；不要真实等待。e2e 总时长约 11 秒。
- [全部] 注入指针期间（e2e 全程），触发角监视忽略真实键鼠事件；外部点击、Esc 仍由场景直接调用处理函数。

## 来自 09（截图接收）

- [10] “关于”的截图监听状态直接调用门面 `assistant.screenshot_status()`（文案由核心维护）。
- [全部] 真实截图、屏幕录制权限下的 CGWindowList 工具栏检测、真实通知列入人工清单；全局按键监听按规格不做。e2e 用隔离目录模式（`ScreenshotsIn`），截图文件的创建时间取自真实文件系统，所以截图场景须排在会推进受控时钟的场景（吊栏卡片、触发角）之前。

## 来自 07（剪贴板历史）

- [08] 设置下发用门面 `set_records_clipboard` 与 `set_clipboard_retention_days`，改保留天数后调用 `prune_clipboard_history`；菜单快捷键显示改用设置值（现为 `Hotkeys::menu_suffix` 按绑定计算）。
- [10] 菜单“打开剪贴板历史”目前单独成段，整理菜单顺序时并入“展开/收起、打开最近”一组。
- [10] e2e 骨架场景“吊栏展开后应成为 key 窗口”在本环境曾间歇失败（主会话 3 次复跑均通过），10 需确认其稳定性。
- [全部] 超长判断按 Rust 字符数，Swift 按字素簇，组合字符边界略有差异（已知差异）。

## 来自 08（设置）

- [10] 菜单“设置…”目前独立成段（在“新建、导入”之后、“退出”之前），需并入“打开存储目录 / 设置… / 关于”一组。
- [10] 去掉 `TriggerBlock::About` 的 `allow(dead_code)`，关于窗口显示/关闭时用 `app.trigger.set_block`。
- [10] “关于”的快捷键显示用 `assistant.settings()`，可用状态用 `app.hotkeys.is_registered`（设置窗口打开期间为不可用）。
- [全部] 设置窗口关闭靠事件泵钩子 `settings_window::tick` 补做收尾（约 0.1 秒延迟）。
- [已知差异] `apply_settings` 写盘前把保留天数夹到 1–30，Swift 版写盘原样、加载时才夹；界面不可达。

## 来自 17（自动选中不记访问）

- [全部] 编辑窗口是 NSWindow 子类 `AgentAssistantRSEditorWindow`（`editor/window.rs`），`sendEvent:` 识别点击标签栏上的 `NSTabButton` 并调用 `editor::on_tab_clicked`；新建编辑窗口一律经 `make_window`。
- [已被 18 取代] ~~访问记录状态在 `Editors`（`unselected` / `front` / `auto_pick_pending`）~~：v1.5 起窗口成为 key 不记访问，这套状态与事件泵兜底已删除。
- [参考] 关闭选中标签时，相邻标签成为 key 发生在 `windowWillClose:` 之前（此时窗口已离开标签组）。v1.5 起不再据此登记自动选中。
- [全部] 本应用没有“窗口”菜单，合成的 ⌃Tab 按键不会切换标签。18 起 e2e 不再静默改用 `selectNextTab:`：合成按键未切换时登记未验证项，菜单动作路径单独断言。
- [全部] e2e：`AARS_E2E_ONLY=<场景名片段>` 只跑部分场景（开发用；18 起 accept.sh 检测到任何 AARS_E2E* 变量即判失败）；`app.trigger.inject_screens(Some(..))` 注入屏幕几何，场景结束必须 `inject_screens(None)`。

## 来自 18（只认鼠标点击标签记访问）

- [全部] 编辑窗口内记访问的唯一入口是 `editor::on_tab_clicked`：`AgentAssistantRSEditorWindow` 的 `sendEvent:` 在标签（`NSTabButton`）上按下时记下位置，`LeftMouseDragged` 移动超过 `CLICK_SLOP`（4 点）即视为拖动；`LeftMouseUp` 仍在容差内才算点击，父类处理完后给组里的选中标签记访问。窗口代理不再实现 `windowDidBecomeKey:`。
- [全部] 其他记访问入口不变：打开（`open_file` / `reuse_window` / 批量打开的点中项）、“＋”新建、导入、粘贴、拖出成功、自动保存（核心 `save_text` 按存储规则记访问）。
- [全部] 实测（本进程合成事件）：点击标签时按下、抬起都经过窗口 `sendEvent:`，标签按钮不进跟踪循环；合成拖动 260 点能真实调整标签顺序。真实窗口服务器下的点击 / 拖动需主人实机确认。
- [全部] accept.sh 开头 `reject_dev_switches`（`lib-unverified.sh`）：环境里有任何已导出的 `AARS_E2E*` 变量即判失败；开发时用 `AARS_E2E_ONLY` 请直接运行 e2e 包，不要经 accept.sh。
- [后续] 键盘切换标签（⌃Tab / ⌘⇧]）在本应用里可能根本不生效（没有“窗口”菜单），若主人需要键盘切换，另开任务补“窗口”菜单；补上后 e2e 的未验证项“键盘 ⌃Tab / ⌃⇧Tab 切换标签不记访问（真实键盘路径）”应自动转为真实断言。

## 来自 19（吊栏与编辑窗口的键盘焦点）

- [全部] 展开吊栏一律经 `actions::present_shelf`（不要直接调 `Shelf::present`）：它按展开前的键盘焦点决定吊栏是否成为 key，并记下要归还焦点的编辑窗口。收起时用 `actions::hide_shelf` 才会归还焦点；随后要让别的窗口成为 key 的路径（打开文件）用 `app.shelf.hide()`。
- [全部] e2e：菜单栏图标左键用 `tray::left_click_for_e2e`；`e2e/ime_focus.rs` 的 `press` / `type_keys` / `focused` 已开放给同目录场景复用。
