//! 剪贴板监视（任务单 07）：0.5 秒轮询剪贴板变化，把快照交给核心；启动及每 600 秒清理；
//! 提供“打开剪贴板历史”动作与菜单项。
//!
//! 业务规则（忽略类型、首个快照基线、去重、清理、渲染）都在核心门面，这里只做：
//! - 读剪贴板：变化计数、类型列表、文字，加前台应用标识（前台是本应用时取当前编辑窗口的文件路径）；
//! - 事件泵钩子 [`tick`]；
//! - 动作 [`open_history`]（⌃⌥V、右键菜单）与菜单分区 [`section`]。
//!
//! e2e 不轮询通用剪贴板：`AppConfig::poll_clipboard` 为 false 时监视器空转，
//! 场景用 [`ClipboardMonitor::use_pasteboard`] 换上命名剪贴板，或直接调 [`submit_snapshot`] 注入快照。

use std::time::{Duration, Instant};

use agentassistant_core::assistant::ClipboardSnapshot;
use agentassistant_core::store::CLIPBOARD_HISTORY_FILE_NAME;
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSPasteboard, NSPasteboardTypeString, NSWorkspace};

use crate::app::App;
use crate::dialogs;
use crate::hotkeys::HotkeyRole;
use crate::menu::MenuBuilder;

/// 轮询间隔。
const POLL_INTERVAL: Duration = Duration::from_millis(500);
/// 定期清理间隔。
const PRUNE_INTERVAL: Duration = Duration::from_secs(600);

/// 剪贴板监视的外壳状态。
#[derive(Default)]
pub struct ClipboardMonitor {
    /// 被轮询的剪贴板；`None` 表示不轮询（e2e 默认）。
    pasteboard: Option<Retained<NSPasteboard>>,
    /// 上一次处理过的变化计数，相同则不再取快照。
    last_change_count: Option<isize>,
    last_poll: Option<Instant>,
    last_prune: Option<Instant>,
}

impl ClipboardMonitor {
    /// 输入：是否轮询通用剪贴板（普通模式 true；e2e false）。
    pub fn new(poll_general: bool) -> Self {
        Self {
            pasteboard: poll_general.then(NSPasteboard::generalPasteboard),
            ..Self::default()
        }
    }

    /// 换成另一块剪贴板轮询（`None` 停止轮询）；变化计数基线重新开始，换上时已有的内容不记录。
    pub fn use_pasteboard(&mut self, pasteboard: Option<Retained<NSPasteboard>>) {
        self.pasteboard = pasteboard;
        self.last_change_count = None;
        self.last_poll = None;
    }
}

/// 读出剪贴板的当前快照：变化计数、类型列表、文字与来源提示。
pub fn read_snapshot(pasteboard: &NSPasteboard) -> ClipboardSnapshot {
    let types = pasteboard
        .types()
        .map(|types| types.iter().map(|t| t.to_string()).collect())
        .unwrap_or_default();
    let text = pasteboard
        .stringForType(unsafe { NSPasteboardTypeString })
        .map(|s| s.to_string());
    let (source_bundle_id, source_path) = current_source();
    ClipboardSnapshot {
        change_count: pasteboard.changeCount() as i64,
        types,
        text,
        source_bundle_id,
        source_path,
    }
}

/// 来源提示：前台应用标识；前台是本应用时取当前 key 窗口（编辑窗口）的文件路径。
/// 来源只用于判断是否代码，不写入文件。
fn current_source() -> (Option<String>, Option<String>) {
    let Some(app) = NSWorkspace::sharedWorkspace().frontmostApplication() else {
        return (None, None);
    };
    let bundle_id = app.bundleIdentifier().map(|s| s.to_string());
    let own_file = (app.processIdentifier() as u32 == std::process::id())
        .then(|| {
            let mtm = objc2::MainThreadMarker::new()?;
            let window = NSApplication::sharedApplication(mtm).keyWindow()?;
            let url = window.representedURL()?;
            url.path().map(|p| p.to_string())
        })
        .flatten();
    (bundle_id, own_file)
}

/// 把一份快照交给核心；写出展示文件时通知编辑窗口热重载并刷新吊栏。保存失败只写日志。
pub fn submit_snapshot(app: &mut App, snapshot: &ClipboardSnapshot) {
    match app.assistant.observe_clipboard(snapshot) {
        Ok(true) => after_write(app),
        Ok(false) => {}
        Err(error) => eprintln!("剪贴板历史保存失败：{error}"),
    }
}

/// 展示文件已改写：编辑窗口（无未保存改动）立即重载，吊栏可见时刷新卡片。
pub fn after_write(app: &mut App) {
    crate::editor::request_reload(app);
    crate::editor::refresh_shelf(app);
}

/// 事件泵钩子：每 0.5 秒轮询一次剪贴板；首次运行及每 600 秒清理过期记录。
pub fn tick(app: &mut App) {
    let now = Instant::now();
    if app
        .clipboard
        .last_prune
        .is_none_or(|t| now.duration_since(t) >= PRUNE_INTERVAL)
    {
        app.clipboard.last_prune = Some(now);
        match app.assistant.prune_clipboard_history() {
            Ok(true) => after_write(app),
            Ok(false) => {}
            Err(error) => eprintln!("剪贴板历史清理失败：{error}"),
        }
    }

    // 记录关闭时停止轮询（设置里的开关）；重新开启后变化计数基线从头开始。
    if !app.assistant.records_clipboard() {
        app.clipboard.last_change_count = None;
        app.clipboard.last_poll = None;
        return;
    }
    let Some(pasteboard) = app.clipboard.pasteboard.clone() else {
        return;
    };
    if app
        .clipboard
        .last_poll
        .is_some_and(|t| now.duration_since(t) < POLL_INTERVAL)
    {
        return;
    }
    app.clipboard.last_poll = Some(now);
    let count = pasteboard.changeCount();
    if app.clipboard.last_change_count == Some(count) {
        return;
    }
    app.clipboard.last_change_count = Some(count);
    let snapshot = read_snapshot(&pasteboard);
    submit_snapshot(app, &snapshot);
}

/// 动作：打开剪贴板历史（⌃⌥V、右键菜单）。没有记录时也先生成“暂无记录。”文件。
pub fn open_history(app: &mut App) {
    match app.assistant.ensure_clipboard_history_file() {
        Ok(name) => {
            debug_assert_eq!(name, CLIPBOARD_HISTORY_FILE_NAME);
            crate::editor::refresh_shelf(app);
            crate::editor::open_file(app, &name);
        }
        Err(error) => dialogs::show_error(app.mtm, &error.to_string()),
    }
}

/// 右键菜单分区：打开剪贴板历史（快捷键后缀与不可用提示见 `Hotkeys::menu_suffix`）。
/// 原版把它与“展开/收起”“打开最近访问文件”排成一组，任务单 10 整理菜单顺序时再合并。
pub fn section(app: &App, menu: &mut MenuBuilder) {
    let title = format!(
        "打开剪贴板历史{}",
        app.hotkeys.menu_suffix(HotkeyRole::Clipboard)
    );
    menu.item(&title, true, open_history);
    menu.separator();
}
