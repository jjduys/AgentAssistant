//! 编辑与预览窗口：同文件单窗口、防抖保存、关闭前保存、热重载；以及卡片的“打开 / 移出”流程
//!（任务单 04）。
//!
//! 结构：
//! - [`Editors`]：App 字段，持有全部打开的窗口（键为托管文件名）；
//! - 卡片事件（点击 / ×  / 拖出被接收）经 [`push_card_action`] 入队，由事件泵钩子 [`tick`] 执行；
//! - 窗口事件（将关闭 / 成为前台 / 已关闭 / 文本改变）由 `window.rs` 的窗口代理经 `with_app` 回到这里；
//! - 事件泵每 0.1 秒：处理卡片动作、到期的防抖保存（停顿 0.35 秒）、无改动窗口的磁盘热重载。
//!
//! 业务规则（解码、原子保存、访问记录、回收站）全部在核心门面，这里只管窗口。

mod window;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use agentassistant_core::assistant::OpenTarget;
use agentassistant_core::Assistant;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, Message};
use objc2_app_kit::{
    NSApplication, NSColor, NSImageView, NSTextField, NSTextView, NSWindow, NSWindowOrderingMode,
};
use objc2_foundation::{NSDate, NSDateFormatter, NSDateFormatterStyle, NSString};

use crate::app::{actions, with_app, App};
use crate::dialogs;
use window::{Built, EditorDelegate};

/// 编辑停顿多久后自动保存。
pub const SAVE_DEBOUNCE: Duration = Duration::from_millis(350);
/// 无改动窗口检查磁盘变化的间隔。
const RELOAD_INTERVAL: Duration = Duration::from_millis(500);
/// 关闭被保存失败拦下时的提示。
const CLOSE_BLOCKED: &str = "文件尚未保存，窗口将保留。请检查存储目录和可用空间，然后重试。";
/// 移出前保存失败的提示。
const REMOVE_BLOCKED: &str = "当前修改保存失败，请先处理编辑窗口。";

// ───────────────────────────── 卡片动作队列 ─────────────────────────────

/// 一次批量打开（单击卡片、⌃⌥Return 共用，任务单 14–16）：触发那一刻快照下来的打开集合与点中项。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchOpen {
    /// 打开集合，左旧右新（单击卡片：mouseUp 那一刻卡片条可见的卡片；⌃⌥Return：吊栏默认展示的卡片）。
    pub names: Vec<String>,
    /// 点中项：最后被选中、成为 key，且唯一记访问的文件（单击的卡片；⌃⌥Return 为最新文件）。
    pub selected: String,
}

/// 卡片鼠标事件（及 ⌃⌥Return）产生的待处理动作。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CardAction {
    /// 批量打开：把快照里的文件作为标签打开，选中点中项。
    Open(BatchOpen),
    /// 点击 ×：移出到废纸篓。
    Remove(String),
    /// 卡片被拖出且被其他应用接收：记录访问。
    DragAccepted(String),
    /// 标签栏“＋”（原生新建标签）：任务单 13 接入。
    NewTab,
}

thread_local! {
    static PENDING: RefCell<Vec<CardAction>> = const { RefCell::new(Vec::new()) };
}

/// 卡片视图把动作放进队列（事件泵稍后执行）。
pub fn push_card_action(action: CardAction) {
    PENDING.with(|q| q.borrow_mut().push(action));
}

fn take_card_actions() -> Vec<CardAction> {
    PENDING.with(|q| std::mem::take(&mut *q.borrow_mut()))
}

// ───────────────────────────── 窗口状态 ─────────────────────────────

/// 一个已打开的编辑 / 预览窗口。
pub struct EditorWindow {
    window: Retained<NSWindow>,
    /// 窗口代理（AppKit 只弱引用代理，由这里持有）。
    _delegate: Retained<EditorDelegate>,
    text: Option<Retained<NSTextView>>,
    image: Option<Retained<NSImageView>>,
    status: Retained<NSTextField>,
    /// 有未保存的改动。
    dirty: bool,
    /// 防抖保存的到期时刻。
    save_at: Option<Instant>,
}

impl EditorWindow {
    fn from_built(b: Built) -> Self {
        Self {
            window: b.window,
            _delegate: b.delegate,
            text: b.text,
            image: b.image,
            status: b.status,
            dirty: false,
            save_at: None,
        }
    }

    /// 文本窗口里当前的全文。
    fn current_text(&self) -> Option<String> {
        self.text.as_ref().map(|t| t.string().to_string())
    }

    fn set_status(&self, text: &str, failed: bool) {
        self.status.setStringValue(&NSString::from_str(text));
        let color = if failed {
            NSColor::systemRedColor()
        } else {
            NSColor::secondaryLabelColor()
        };
        self.status.setTextColor(Some(&color));
    }

    fn set_saved_status(&self) {
        let time = NSDateFormatter::localizedStringFromDate_dateStyle_timeStyle(
            &NSDate::now(),
            NSDateFormatterStyle::NoStyle,
            NSDateFormatterStyle::MediumStyle,
        );
        self.set_status(&format!("已自动保存 · {time} · UTF-8"), false);
    }

    /// 立即保存（有未保存改动时）。输出：是否成功（没有改动也算成功）。
    /// 失败时在窗口状态行显示“保存失败：…”，改动保持未保存。
    fn flush(&mut self, assistant: &mut Assistant, name: &str) -> bool {
        self.save_at = None;
        if !self.dirty {
            return true;
        }
        let Some(text) = self.current_text() else {
            return true;
        };
        match assistant.save_text(name, &text) {
            Ok(()) => {
                self.dirty = false;
                self.window.setDocumentEdited(false);
                self.set_saved_status();
                true
            }
            Err(error) => {
                self.set_status(&format!("保存失败：{error}"), true);
                false
            }
        }
    }
}

/// 全部打开的编辑 / 预览窗口。
#[derive(Default)]
pub struct Editors {
    windows: HashMap<String, EditorWindow>,
    /// 已关闭、等下个周期再释放的窗口（不在窗口自己的回调里销毁它）。
    closing: Vec<EditorWindow>,
    last_reload: Option<Instant>,
    /// 尚未经用户选中的标签（任务单 15、17）：随批量打开一并打开的标签，以及关闭 / 移出选中标签后
    /// 系统自动选中的相邻标签。它们成为 key 不记访问；只有用户选中（点击标签、键盘切换标签）才解除标记
    /// 并记访问（见 [`on_became_key`]、[`on_tab_clicked`]）。
    unselected: HashSet<String>,
    /// 标签组里最近一次已知的选中标签（它成为 key，或本应用明确打开 / 选中了它）。用来区分
    /// “同一个标签再次成为 key”（应用重新激活、吊栏收起）与“用户从另一个仍开着的标签切换过来”。
    front: Option<String>,
    /// 刚关闭 / 移出了标签组里的选中标签，系统即将（或已经）自动选中相邻标签：下一次成为 key 的标签，
    /// 或下个事件泵周期时组里的选中标签，就是被自动选中的那个（任务单 17，基于状态）。
    auto_pick_pending: bool,
}

impl Editors {
    /// 本应用明确打开 / 选中了该文件的标签（点卡片、快捷键、“＋”等）：它成为选中标签，不再是自动选中。
    fn set_front(&mut self, name: &str) {
        self.unselected.remove(name);
        self.front = Some(name.to_string());
        self.auto_pick_pending = false;
    }

    /// 窗口对应的文件名（按窗口对象比对）。
    fn name_of(&self, window: &NSWindow) -> Option<String> {
        self.windows
            .iter()
            .find(|(_, w)| std::ptr::eq(&*w.window, window))
            .map(|(name, _)| name.clone())
    }

    /// 编辑标签组当前选中的标签对应的文件名（所有编辑窗口在同一组；取任一窗口的组）。
    fn selected_tab(&self) -> Option<String> {
        let any = self.windows.values().next()?;
        let selected = any.window.tabGroup()?.selectedWindow()?;
        self.name_of(&selected)
    }

    /// 即将关闭的窗口是否是一个多标签组里的选中标签（关掉它系统会自动选中相邻标签）。
    fn closing_selected_tab(window: &NSWindow) -> bool {
        let Some(group) = window.tabGroup() else {
            return false;
        };
        group.windows().len() > 1
            && group
                .selectedWindow()
                .is_some_and(|s| std::ptr::eq(&*s, window))
    }

    /// 该文件是否已有窗口。
    pub fn has_window(&self, name: &str) -> bool {
        self.windows.contains_key(name)
    }

    /// 已打开的窗口数。
    pub fn window_count(&self) -> usize {
        self.windows.len()
    }

    /// 该文件的窗口句柄（e2e 在 `App` 闭包外对它操作，例如最小化、置前、performClose）。
    pub fn window(&self, name: &str) -> Option<Retained<NSWindow>> {
        self.windows.get(name).map(|w| w.window.clone())
    }

    /// 文本窗口里当前的全文；图片窗口或无窗口为 `None`。
    pub fn text_of(&self, name: &str) -> Option<String> {
        self.windows.get(name)?.current_text()
    }

    /// 图片窗口是否含载入了图片的图片视图；文本窗口或无窗口为 `None`。
    pub fn image_loaded(&self, name: &str) -> Option<bool> {
        let view = self.windows.get(name)?.image.as_ref()?;
        Some(view.image().is_some())
    }

    /// 窗口底部状态行文字。
    pub fn status_of(&self, name: &str) -> Option<String> {
        Some(self.windows.get(name)?.status.stringValue().to_string())
    }

    /// 是否有未保存改动。
    pub fn is_dirty(&self, name: &str) -> Option<bool> {
        Some(self.windows.get(name)?.dirty)
    }

    /// 文本窗口里的 NSTextView（e2e 在 `App` 闭包外改文字，走与键盘输入相同的 `textDidChange` 路径；
    /// 不能在闭包内改，否则窗口代理回调会遇到 App 重入而丢失）。
    pub fn text_view(&self, name: &str) -> Option<Retained<NSTextView>> {
        self.windows.get(name)?.text.clone()
    }

    /// 保存全部窗口的未保存改动（退出前调用，任务单 10）。任一失败返回 `false`。
    #[allow(dead_code)] // 任务单 10 的退出保护使用
    pub fn flush_all(&mut self, assistant: &mut Assistant) -> bool {
        let mut all_ok = true;
        for (name, w) in self.windows.iter_mut() {
            all_ok &= w.flush(assistant, name);
        }
        all_ok
    }
}

// ───────────────────────────── 打开 / 移出流程 ─────────────────────────────

/// 激活本应用（附属应用也要激活才能让窗口成为前台）。
#[allow(deprecated)] // `activate()` 需要 macOS 14，最低支持 13
fn activate_app(mtm: MainThreadMarker) {
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
}

/// 把窗口恢复（取消最小化）并置前。
fn bring_to_front(window: &NSWindow) {
    window.deminiaturize(None);
    window.makeKeyAndOrderFront(None);
}

/// 点击卡片打开文件：已有窗口则恢复并置前，否则按类型建文本编辑窗口或图片预览窗口。
/// 失败时提示并重新展开吊栏。输入：托管文件名。
pub fn open_file(app: &mut App, name: &str) {
    if app.editors.has_window(name) {
        reuse_window(app, name);
        return;
    }
    match app.assistant.open_file(name) {
        Ok(target) => present(app, target),
        Err(error) => {
            dialogs::show_error(app.mtm, &error.to_string());
            actions::show_shelf(app);
        }
    }
}

/// 标签栏“＋”被点：用核心的新建文档门面建 Markdown 笔记（名称为空即默认“未命名”，重名由
/// 存储层避让；内容为 MD 模板；不弹命名框），核心已把它记为最新访问；刷新吊栏后经
/// `open_file` 在同一标签组的新标签打开并选中。失败时弹错误提示。
fn new_tab_requested(app: &mut App) {
    match app.assistant.create_document("", "md") {
        Ok(name) => {
            refresh_shelf(app);
            open_file(app, &name);
        }
        Err(error) => dialogs::show_error(app.mtm, &error.to_string()),
    }
}

/// 把新窗口合入已有编辑窗口的标签组（没有已开窗口则它自成一组），固定追加在该组末尾。
/// 目标组：当前 key 窗口所在的编辑标签组；key 窗口不是编辑窗口时，取窗口表里按文件名排序最小的
/// 编辑窗口所在组（确定性，不依赖 HashMap 遍历顺序）。锚点取该组 `NSWindowTabGroup.windows` 的最后一个。
fn join_tab_group(app: &App, window: &NSWindow) {
    let others = || {
        app.editors
            .windows
            .iter()
            .filter(|(_, w)| !std::ptr::eq(&*w.window, window))
    };
    let key = NSApplication::sharedApplication(app.mtm).keyWindow();
    let seed = key
        .as_ref()
        .and_then(|k| others().find(|(_, w)| std::ptr::eq(&*w.window, &**k)))
        .or_else(|| others().min_by_key(|(name, _)| name.as_str()))
        .map(|(_, w)| w.window.clone());
    let Some(seed) = seed else { return };
    let last = seed
        .tabGroup()
        .and_then(|g| g.windows().lastObject())
        .unwrap_or(seed);
    // 以组内最后一个窗口为锚点，插在它之后即追加到末尾。
    last.addTabbedWindow_ordered(window, NSWindowOrderingMode::Above);
}

/// 标签栏始终可见：只有一个标签时系统默认隐藏，需要主动切换一次。
fn ensure_tab_bar_visible(window: &NSWindow) {
    if window.tabGroup().is_some_and(|g| !g.isTabBarVisible()) {
        window.toggleTabBar(None);
    }
}

/// ⌃⌥Return（及右键菜单“打开最近访问文件”）：在按键处理时快照吊栏“默认展示”的卡片
/// （停在最新一端的那几张，最多 7 张；与卡片条滚动位置、吊栏是否收起无关），以最新文件为点中项，
/// 交给与单击卡片相同的批量打开逻辑（任务单 16，用户故事 85–86）。
/// 默认展示的数量按吊栏实际展开所在屏幕的宽度计算（任务单 17）：正展开时取当前位置，收起时取最近一次
/// 展开的位置；从未展开过时取展开吊栏的默认屏幕（主屏）。
/// 吊栏为空时沿用原行为：有更早的文件就打开最近的那一个，没有文件则展开吊栏。
pub fn open_latest(app: &mut App) {
    let shelf_width = match app.shelf.expanded_frame() {
        Some(frame) => frame.width,
        None => {
            app.assistant
                .shelf_frame(crate::shelf::visible_frame(app.mtm))
                .width
        }
    };
    match app.assistant.shelf_default_shown(shelf_width) {
        Ok(names) if !names.is_empty() => {
            let selected = names.last().cloned().unwrap_or_default();
            push_card_action(CardAction::Open(BatchOpen { names, selected }));
            return;
        }
        Ok(_) => {}
        Err(error) => {
            dialogs::show_error(app.mtm, &error.to_string());
            actions::show_shelf(app);
            return;
        }
    }
    match app.assistant.open_latest_file() {
        Ok(Some(target)) => present(app, target),
        Ok(None) => actions::show_shelf(app),
        Err(error) => {
            dialogs::show_error(app.mtm, &error.to_string());
            actions::show_shelf(app);
        }
    }
}

/// 已有窗口：记录访问、恢复并置前（被明确打开，即视为用户已选中）。
fn reuse_window(app: &mut App, name: &str) {
    app.editors.set_front(name);
    if let Err(error) = app.assistant.touch_file(name) {
        eprintln!("访问记录保存失败：{error}");
    }
    app.shelf.hide();
    activate_app(app.mtm);
    if let Some(window) = app.editors.window(name) {
        bring_to_front(&window);
    }
}

/// 核心已打开文件（并记录访问）：复用窗口或新建窗口，收起吊栏并激活本应用。
fn present(app: &mut App, target: OpenTarget) {
    let name = target.name().to_string();
    app.editors.set_front(&name);
    app.shelf.hide();
    activate_app(app.mtm);
    if let Some(window) = app.editors.window(&name) {
        bring_to_front(&window);
        return;
    }
    add_tab(app, &target, true, None);
}

/// 建窗口并合入标签组、登记到窗口表。输入：已打开的目标；`select` 为真时选中并置前，
/// 为假时只加标签（不选中、不成为 key；组内没有别的窗口时它自成一组，只能显示）；
/// `before` 给出时插在该标签紧左侧，否则追加到标签组末尾。
fn add_tab(app: &mut App, target: &OpenTarget, select: bool, before: Option<&NSWindow>) {
    let name = target.name().to_string();
    let built = match target {
        OpenTarget::Text { name, path, text } => {
            window::build_text(app.mtm, name, path, text, "已载入 · UTF-8")
        }
        OpenTarget::Image { name, path } => window::build_image(app.mtm, name, path),
    };
    let entry = EditorWindow::from_built(built);
    let first = app.editors.windows.is_empty();
    match before {
        Some(anchor) => anchor.addTabbedWindow_ordered(&entry.window, NSWindowOrderingMode::Below),
        None => join_tab_group(app, &entry.window),
    }
    if select || first {
        bring_to_front(&entry.window);
    }
    ensure_tab_bar_visible(&entry.window);
    if first {
        // 标签栏占用内容区高度，补回去让首个窗口的内容区仍是 1000×720。
        let (w, h) = window::INITIAL_SIZE;
        entry
            .window
            .setContentSize(objc2_foundation::NSSize::new(w, h));
    }
    app.editors.windows.insert(name, entry);
}

/// 批量打开（单击卡片与 ⌃⌥Return 共用，任务单 14–16）：按快照里的顺序把文件作为标签打开。
/// 未开的按吊栏顺序加入标签组（不选中；点中项以外的不记访问，并标记为“未经用户选中”）；
/// 已开的保持原位；点中项走正常打开（记一次访问），最后选中并置前、成为 key。
/// 逐个打开，失败只提示该文件，不影响其余。输入：触发那一刻的快照（之后吊栏怎么变都不影响）。
///
/// 没有已开的编辑窗口时，先建点中项的窗口（组里第一个、也是唯一被显示的窗口），点中项左侧的文件依次插在
/// 它紧左侧、右侧的追加到末尾，顺序仍与吊栏一致；这样随之打开的标签从不成为选中标签，系统也就不会把它们
/// 置为 key（任务单 15：应用在后台时，先显示的窗口会在激活完成前保持选中，迟到的 key 通知会指向它）。
/// 已有标签组时，未开的全部按吊栏顺序追加到末尾。
fn open_batch(app: &mut App, batch: BatchOpen) {
    let BatchOpen {
        mut names,
        selected,
    } = batch;
    let clicked = selected.as_str();
    if !names.iter().any(|n| n == clicked) {
        // 防御：快照里没有点中项时只打开它。
        names = vec![selected.clone()];
    }
    let was_open = app.editors.has_window(clicked);
    let mut anchor = None;
    let clicked_first = app.editors.windows.is_empty();
    if clicked_first && open_tab(app, clicked, true, None) {
        anchor = app.editors.window(clicked);
    }
    let clicked_at = names.iter().position(|n| n == clicked).unwrap_or(0);
    for (index, name) in names.iter().enumerate() {
        // 已开的不重复；点中项已先试过（失败也只提示一次）。
        if app.editors.has_window(name) || (clicked_first && name == clicked) {
            continue;
        }
        let before = anchor.as_deref().filter(|_| index < clicked_at);
        open_tab(app, name, name == clicked, before);
    }
    if !app.editors.has_window(clicked) {
        // 点中的文件打开失败：其余照常已开，重新展开吊栏（与单个打开失败一致）。
        // 此时组里显示的选中标签（冷启动时是随之打开的第一个）没有被用户选中：记为当前选中标签，
        // 它之后再成为 key（应用激活后迟到的 key 通知）按“同一标签再次成为 key”处理，不记访问（任务单 17）。
        if let Some(shown) = app.editors.selected_tab() {
            app.editors.front = Some(shown);
            app.editors.auto_pick_pending = false;
        }
        actions::show_shelf(app);
    } else if was_open {
        reuse_window(app, clicked);
    } else {
        app.editors.set_front(clicked);
        app.shelf.hide();
        activate_app(app.mtm);
        if let Some(window) = app.editors.window(clicked) {
            bring_to_front(&window);
        }
    }
}

/// 批量打开中的一个文件：点中项记访问，其余不记并标记为“未经用户选中”；以不选中方式加入标签组
/// （`before` 见 [`add_tab`]）。失败只提示该文件。输出：是否已打开。
fn open_tab(app: &mut App, name: &str, is_clicked: bool, before: Option<&NSWindow>) -> bool {
    let opened = if is_clicked {
        app.assistant.open_file(name)
    } else {
        app.assistant.open_file_without_access(name)
    };
    match opened {
        Ok(target) => {
            if !is_clicked {
                // 先标记再建窗口：建窗口时系统可能立即把它置为 key。
                app.editors.unselected.insert(name.to_string());
            }
            add_tab(app, &target, false, before);
            true
        }
        Err(error) => {
            dialogs::show_error(app.mtm, &error.to_string());
            false
        }
    }
}

/// 点击 ×：把文件移到废纸篓。正在编辑的文件先保存，保存失败则提示并不移出；
/// 回收站失败时提示，文件与窗口保持原状；成功后关闭窗口并刷新吊栏。
pub fn remove_file(app: &mut App, name: &str) {
    if let Some(entry) = app.editors.windows.get_mut(name) {
        entry.window.makeFirstResponder(None);
        if !entry.flush(&mut app.assistant, name) {
            dialogs::show_error(app.mtm, REMOVE_BLOCKED);
            return;
        }
    }
    if let Err(error) = app.assistant.remove_file(name) {
        dialogs::show_error(app.mtm, &error.to_string());
        return;
    }
    if let Some(entry) = app.editors.windows.remove(name) {
        // 移出的是正在显示的标签：系统会自动选中相邻标签，那不算用户选中（任务单 17）。
        if Editors::closing_selected_tab(&entry.window) {
            app.editors.auto_pick_pending = true;
        }
        // 先移出表再关闭：关闭回调里 `on_will_close` 找不到它即可。
        entry.window.close();
        app.editors.closing.push(entry);
    }
    refresh_shelf(app);
}

/// 按最新内容刷新吊栏数据（内容不变不重建）。吊栏收起时也更新：新建 / 移出后，
/// 下次展开无需额外动作即显示新卡片且排在最新位置；吊栏正显示则立即可见。
pub(crate) fn refresh_shelf(app: &mut App) {
    if let Ok(view) = app.assistant.shelf_view() {
        app.shelf.update(&view);
    }
}

/// 磁盘上的文件被外部改写（如剪贴板历史更新）：让事件泵在下个周期立即检查无改动窗口的热重载。
pub(crate) fn request_reload(app: &mut App) {
    app.editors.last_reload = None;
}

// ───────────────────────────── 窗口事件（窗口代理调用）─────────────────────────────

/// 窗口将要关闭：先强制保存；失败则提示并拦下关闭；放行时若关的是正在显示的标签，登记“系统即将自动选中”。
/// App 正被占用（重入）时不放行（未保存的改动可能丢失）：拦下本次关闭，借用释放后再对该窗口
/// 发一次关闭请求，由正常保护逻辑处理。输入：文件名与该窗口。输出：是否允许关闭。
pub(crate) fn on_should_close(name: &str, window: &NSWindow) -> bool {
    let checked = with_app(|app| {
        let Some(entry) = app.editors.windows.get_mut(name) else {
            return true;
        };
        if entry.flush(&mut app.assistant, name) {
            // 放行关闭的是正在显示的标签：系统随后会自动选中相邻标签并让它成为 key（实测发生在
            // `windowWillClose:` 之前，此后窗口已离开标签组），那不算用户选中（任务单 17）。
            if Editors::closing_selected_tab(window) {
                app.editors.auto_pick_pending = true;
            }
            true
        } else {
            dialogs::show_error(app.mtm, CLOSE_BLOCKED);
            false
        }
    });
    match checked {
        Some(allowed) => allowed,
        None if crate::app::app_busy() => {
            let window = window.retain();
            crate::app::defer(move || window.performClose(None));
            false
        }
        None => true,
    }
}

/// 窗口成为前台：记录访问（原版“窗口成为前台即记访问”）。例外（任务单 15、17，规格 v1.4“访问记录只认
/// 用户主动选中”），判定全部基于状态，与时间、机器速度、应用是否在前台无关：
/// - 刚关闭 / 移出了选中标签（`auto_pick_pending`）：这次成为 key 的是系统自动选中的相邻标签——标记为
///   “未经用户选中”，不记访问；
/// - 成为 key 的窗口此刻不是标签组的选中标签（批量打开期间、事后迟到的 key 通知指向隐藏标签）——不记；
/// - 未经用户选中的标签：若它本来就是当前选中标签（`front`，如自动选中后应用重新激活、吊栏收起）——不记；
///   若是从另一个仍开着的标签切换过来（用户点击标签、键盘切换标签）——解除标记并记访问。
pub(crate) fn on_became_key(name: &str) {
    with_app(|app| {
        let Some(window) = app.editors.window(name) else {
            return;
        };
        let editors = &mut app.editors;
        if editors.auto_pick_pending {
            editors.auto_pick_pending = false;
            editors.unselected.insert(name.to_string());
            editors.front = Some(name.to_string());
            return;
        }
        if !is_selected_tab(&window) {
            return;
        }
        let was_front = editors.front.as_deref() == Some(name);
        editors.front = Some(name.to_string());
        if editors.unselected.contains(name) {
            if was_front {
                return;
            }
            editors.unselected.remove(name);
        }
        if let Err(error) = app.assistant.touch_file(name) {
            eprintln!("访问记录保存失败：{error}");
        }
    });
}

/// 用户在标签栏上点击了某个标签（窗口的 `sendEvent:` 识别，见 `window.rs`）：点击后组里的选中标签
/// 就是用户选中的标签。它若“未经用户选中”（随批量打开、系统自动选中），解除标记并记访问——即使它本来
/// 就是选中标签、不会再发 key 通知。其余标签切换由 [`on_became_key`] 记访问。输入：收到点击的窗口。
pub(crate) fn on_tab_clicked(window: &NSWindow) {
    with_app(|app| {
        let Some(selected) = window.tabGroup().and_then(|g| g.selectedWindow()) else {
            return;
        };
        let Some(name) = app.editors.name_of(&selected) else {
            return;
        };
        if !app.editors.unselected.contains(&name) {
            return;
        }
        app.editors.set_front(&name);
        if let Err(error) = app.assistant.touch_file(&name) {
            eprintln!("访问记录保存失败：{error}");
        }
    });
}

/// 该窗口此刻是否是它所在标签组的选中标签（不在标签组里视为是）。
///
/// 为什么用它（任务单 15）：批量打开结束时选中的是点中项，随之打开的标签都是未选中（隐藏）的标签，
/// 系统事后迟到的 key 通知指向的是已不再选中的窗口；隐藏的标签只有经用户操作（点击标签栏、键盘切换标签）
/// 或本应用明确打开它（`reuse_window` / `present`）才会成为选中标签。
/// 不用 `NSApp.currentEvent`：实测用户点击标签后，“成为 key”是在随后的 AppKitDefined 事件里送达的，
/// 不在那次鼠标事件之内。
fn is_selected_tab(window: &NSWindow) -> bool {
    match window.tabGroup().and_then(|g| g.selectedWindow()) {
        Some(selected) => std::ptr::eq(&*selected, window),
        None => true,
    }
}

/// 窗口已关闭：从表里移除（窗口对象留到下个周期再释放）。
pub(crate) fn on_will_close(name: &str) {
    with_app(|app| {
        app.editors.unselected.remove(name);
        if let Some(entry) = app.editors.windows.remove(name) {
            // 已关闭的窗口对象还会留一个周期；先把它从标签组摘出，避免标签栏里出现幽灵标签。
            if let Some(group) = entry.window.tabGroup() {
                group.removeWindow(&entry.window);
            }
            entry
                .window
                .setTabbingMode(objc2_app_kit::NSWindowTabbingMode::Disallowed);
            entry.window.orderOut(None);
            app.editors.closing.push(entry);
        }
    });
}

/// 文本被改动：标记未保存，0.35 秒后保存。
pub(crate) fn on_text_changed(name: &str) {
    with_app(|app| {
        if let Some(entry) = app.editors.windows.get_mut(name) {
            entry.dirty = true;
            entry.window.setDocumentEdited(true);
            entry.set_status("正在保存…", false);
            entry.save_at = Some(Instant::now() + SAVE_DEBOUNCE);
        }
    });
}

// ───────────────────────────── 事件泵 ─────────────────────────────

/// 事件泵钩子：执行卡片动作、到期的防抖保存、无改动窗口的热重载，并释放已关闭的窗口。
pub fn tick(app: &mut App) {
    app.editors.closing.clear();
    // 关闭 / 移出选中标签后，系统自动选中的相邻标签一直没有成为 key（吊栏是 key 窗口、屏幕锁定、
    // 关闭发生在事件泵内而 key 通知被忽略）：此刻组里的选中标签就是被自动选中的那个（任务单 17）。
    if app.editors.auto_pick_pending {
        app.editors.auto_pick_pending = false;
        if let Some(picked) = app.editors.selected_tab() {
            app.editors.unselected.insert(picked.clone());
            app.editors.front = Some(picked);
        }
    }

    for action in take_card_actions() {
        match action {
            CardAction::Open(batch) => open_batch(app, batch),
            CardAction::Remove(name) => remove_file(app, &name),
            CardAction::NewTab => new_tab_requested(app),
            CardAction::DragAccepted(name) => {
                if let Err(error) = app.assistant.touch_file(&name) {
                    eprintln!("访问记录保存失败：{error}");
                }
                refresh_shelf(app);
            }
        }
    }

    let now = Instant::now();
    for (name, entry) in app.editors.windows.iter_mut() {
        if entry.save_at.is_some_and(|due| due <= now) {
            entry.flush(&mut app.assistant, name);
        }
    }

    // 热重载：没有未保存改动时，磁盘内容变了（如剪贴板历史更新）就载入新内容。
    if app
        .editors
        .last_reload
        .is_none_or(|t| now.duration_since(t) >= RELOAD_INTERVAL)
    {
        app.editors.last_reload = Some(now);
        for (name, entry) in &app.editors.windows {
            if entry.dirty {
                continue;
            }
            let (Some(view), Ok(disk)) = (&entry.text, app.assistant.reload_text(name)) else {
                continue;
            };
            if view.string().to_string() != disk {
                view.setString(&NSString::from_str(&disk));
            }
        }
    }
}
