//! 对话框：错误提示（标题“操作未完成”，警告样式，见行为清单 `Models.swift:191-194`）。
//! 任务单 03 在此加名称输入框与导入面板。
//!
//! 非交互模式（`--e2e`）下不弹任何模态窗口，改为记录文案，e2e 用 [`take_recorded`] 断言。

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAlertStyle, NSApplication, NSFloatingWindowLevel,
    NSTextField,
};
use objc2_foundation::{
    NSPoint, NSRect, NSRunLoop, NSRunLoopCommonModes, NSSize, NSString, NSTimer,
};

use crate::app::{with_app, App};

/// 排队的模态任务。
type ModalJob = Box<dyn FnOnce(MainThreadMarker)>;

thread_local! {
    static INTERACTIVE: Cell<bool> = const { Cell::new(true) };
    static RECORDED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// 非交互模式下记录的信息框（标题，正文）。
    static RECORDED_INFO: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
    /// 非交互模式下名称输入框的预置回答（`None` 表示取消）；队列空时回答默认值。
    /// 待显示的模态任务（交互模式）：在 `with_app` 借用之外、由一次性定时器逐个执行。
    static JOBS: RefCell<VecDeque<ModalJob>> = const { RefCell::new(VecDeque::new()) };
    /// 正在执行模态任务（防止模态运行循环里重入）。
    static DRAINING: Cell<bool> = const { Cell::new(false) };
    /// e2e 用：模态期间由 common 模式定时器反复调用，返回 `true` 时结束模态。
    static MODAL_PROBE: RefCell<Option<Box<dyn FnMut() -> bool>>> = const { RefCell::new(None) };
    static SCRIPTED_PROMPTS: RefCell<VecDeque<Option<String>>> = const { RefCell::new(VecDeque::new()) };
}

/// 设置是否允许弹出模态对话框。
pub fn set_interactive(interactive: bool) {
    INTERACTIVE.with(|flag| flag.set(interactive));
}

/// 是否允许弹出模态对话框（非交互模式只记录）。
pub fn is_interactive() -> bool {
    INTERACTIVE.with(Cell::get)
}

/// 排队一个模态任务：不在当前调用栈里运行（调用方通常还握着 `with_app` 的借用，
/// 在借用内跑模态会让事件泵 tick 整段跳过），而是由 common 模式的一次性定时器在借用之外执行，
/// 模态期间应用定时器照常触发。任务内要回到应用状态时自行调用 `with_app`。
pub fn defer(job: impl FnOnce(MainThreadMarker) + 'static) {
    JOBS.with(|q| q.borrow_mut().push_back(Box::new(job)));
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let block = RcBlock::new(move |_timer: std::ptr::NonNull<NSTimer>| drain_jobs(mtm));
    // SAFETY: 块在主线程的运行循环里执行；定时器加入 common 模式，模态运行循环中也能触发。
    unsafe {
        let timer = NSTimer::timerWithTimeInterval_repeats_block(0.0, false, &block);
        NSRunLoop::currentRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes);
    }
}

fn drain_jobs(mtm: MainThreadMarker) {
    if DRAINING.with(|d| d.replace(true)) {
        return; // 外层循环会继续取队列
    }
    while let Some(job) = JOBS.with(|q| q.borrow_mut().pop_front()) {
        job(mtm);
    }
    DRAINING.with(|d| d.set(false));
}

/// 模态流程：`work` 在借用之外做模态交互（交互模式）或就地执行（非交互模式，保持 e2e 同步确定），
/// 其结果交给 `done` 回到应用状态继续。
pub fn modal_flow<R: 'static>(
    app: &mut App,
    work: impl FnOnce(MainThreadMarker) -> R + 'static,
    done: impl FnOnce(&mut App, R) + 'static,
) {
    if is_interactive() {
        defer(move |mtm| {
            let result = work(mtm);
            with_app(|app| done(app, result));
        });
    } else {
        let result = work(app.mtm);
        done(app, result);
    }
}

/// 取出并清空非交互模式下记录的提示文案（e2e 用）。
#[allow(dead_code)] // 任务单 03 起的 e2e 场景使用
pub fn take_recorded() -> Vec<String> {
    RECORDED.with(|list| std::mem::take(&mut *list.borrow_mut()))
}

/// 取出并清空非交互模式下记录的信息框（e2e 用）。输出：(标题, 正文) 列表。
pub fn take_recorded_info() -> Vec<(String, String)> {
    RECORDED_INFO.with(|list| std::mem::take(&mut *list.borrow_mut()))
}

/// 显示信息框（“关于”）：置于浮动层、居中，只有“好”按钮。输入：标题、正文。
/// 交互模式下阻塞直到用户确认；非交互模式只记录。
pub fn show_info(mtm: MainThreadMarker, title: &str, body: &str) {
    if !INTERACTIVE.with(Cell::get) {
        RECORDED_INFO.with(|list| {
            list.borrow_mut()
                .push((title.to_string(), body.to_string()))
        });
        return;
    }
    // 附属应用要先激活，模态框才会前置。
    #[allow(deprecated)] // `activate()` 需要 macOS 14，最低支持 13
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(title));
    alert.setInformativeText(&NSString::from_str(body));
    alert.addButtonWithTitle(&NSString::from_str("好"));
    let window = alert.window();
    window.setLevel(NSFloatingWindowLevel);
    window.center();
    window.makeKeyAndOrderFront(None);
    alert.runModal();
}

/// 显示错误提示。输入：用户可见文案。交互模式下排队显示（见 [`defer`]），不阻塞调用方；
/// 非交互模式只记录。
pub fn show_error(_mtm: MainThreadMarker, message: &str) {
    crate::input_trace::trace("dialog.error", || message.to_string());
    if !INTERACTIVE.with(Cell::get) {
        RECORDED.with(|list| list.borrow_mut().push(message.to_string()));
        return;
    }
    let message = message.to_string();
    defer(move |mtm| show_error_blocking(mtm, &message));
}

/// 设置模态探针（e2e 用）：下一个真实模态框显示期间，每 0.1 秒在 common 模式调用一次探针，
/// 探针返回 `true` 即关闭该模态框。用于断言模态期间事件泵仍在运行。
#[allow(dead_code)] // 仅 e2e 使用
pub fn set_modal_probe(probe: Option<Box<dyn FnMut() -> bool>>) {
    MODAL_PROBE.with(|p| *p.borrow_mut() = probe);
}

/// 模态框显示前安装探针定时器（没有探针时返回 `None`）。
fn install_modal_probe(mtm: MainThreadMarker) -> Option<Retained<NSTimer>> {
    let probe = MODAL_PROBE.with(|p| p.borrow_mut().take())?;
    let probe = RefCell::new(probe);
    let block = RcBlock::new(move |_timer: std::ptr::NonNull<NSTimer>| {
        if (probe.borrow_mut())() {
            NSApplication::sharedApplication(mtm).stopModal();
        }
    });
    // SAFETY: 块只在主线程的运行循环里执行；common 模式包含模态运行循环模式。
    unsafe {
        let timer = NSTimer::timerWithTimeInterval_repeats_block(0.1, true, &block);
        NSRunLoop::currentRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes);
        Some(timer)
    }
}

/// 立即显示错误提示并阻塞到用户确认（仅用于进入主循环之前，如装配失败）。
pub fn show_error_blocking(mtm: MainThreadMarker, message: &str) {
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str("操作未完成"));
    alert.setInformativeText(&NSString::from_str(message));
    alert.setAlertStyle(NSAlertStyle::Warning);
    let probe = install_modal_probe(mtm);
    alert.runModal();
    if let Some(timer) = probe {
        timer.invalidate();
    }
}

/// 非交互模式下预置下一个名称输入框的回答（e2e 用）。输入：`Some(文本)` 确认，`None` 取消。
#[allow(dead_code)] // 任务单 03 的 e2e 场景使用
pub fn script_next_prompt(answer: Option<&str>) {
    SCRIPTED_PROMPTS.with(|q| q.borrow_mut().push_back(answer.map(str::to_string)));
}

/// 名称输入框（“创建”/“取消”两个按钮，原版 `App.swift:158-162`）。
/// 输入：对话框标题、输入框默认值。输出：用户确认时的输入文本，取消为 `None`。
/// 非交互模式不弹窗：取预置回答，没有预置则视为确认并返回默认值。
pub fn prompt_text(mtm: MainThreadMarker, title: &str, default: &str) -> Option<String> {
    if !INTERACTIVE.with(Cell::get) {
        return SCRIPTED_PROMPTS
            .with(|q| q.borrow_mut().pop_front())
            .unwrap_or_else(|| Some(default.to_string()));
    }
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(title));
    alert.addButtonWithTitle(&NSString::from_str("创建"));
    alert.addButtonWithTitle(&NSString::from_str("取消"));
    let input = NSTextField::initWithFrame(
        mtm.alloc::<NSTextField>(),
        NSRect::new(NSPoint::ZERO, NSSize::new(300.0, 26.0)),
    );
    input.setStringValue(&NSString::from_str(default));
    alert.setAccessoryView(Some(&input));
    alert.window().setInitialFirstResponder(Some(&input));
    (alert.runModal() == NSAlertFirstButtonReturn).then(|| input.stringValue().to_string())
}
