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

## 来自 03（添加文件）

- [04] 新建文档后只展开吊栏，未打开编辑窗口（原版会打开）；04 做编辑器后在 `add_files::create_document` 里对返回的文件名调用打开。`create_document` 目前丢弃了核心返回的文件名。
- [04/05] 吊栏内容视图已换成 `shelf/drop_canvas.rs` 的 `DropCanvas`（拖入与 ⌘V）；展开时面板 `makeKeyWindow`（不激活应用）以接收 ⌘V。
- [全部] 时钟接口新增 `utc_offset_secs`（默认 0），外壳 `LocalClock` 用系统时区；`FakeClock::set_utc_offset_secs` 可控。
- [全部] e2e 的粘贴/拖入用命名剪贴板，不碰通用剪贴板；真实 ⌘V、真实拖放、导入面板、真实“用此应用打开”列入人工清单。
- [全部] 多个工作区并行跑 `--e2e` 会抢测试快捷键导致“测试用吊栏快捷键应注册成功”失败，需错开运行。
