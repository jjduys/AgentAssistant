//! 对话框：错误提示（标题“操作未完成”，警告样式，见行为清单 `Models.swift:191-194`）。
//! 任务单 03 在此加名称输入框与导入面板。
//!
//! 非交互模式（`--e2e`）下不弹任何模态窗口，改为记录文案，e2e 用 [`take_recorded`] 断言。

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;

use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAlertStyle, NSApplication, NSFloatingWindowLevel,
    NSTextField,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

thread_local! {
    static INTERACTIVE: Cell<bool> = const { Cell::new(true) };
    static RECORDED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// 非交互模式下记录的信息框（标题，正文）。
    static RECORDED_INFO: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
    /// 非交互模式下名称输入框的预置回答（`None` 表示取消）；队列空时回答默认值。
    static SCRIPTED_PROMPTS: RefCell<VecDeque<Option<String>>> = const { RefCell::new(VecDeque::new()) };
}

/// 设置是否允许弹出模态对话框。
pub fn set_interactive(interactive: bool) {
    INTERACTIVE.with(|flag| flag.set(interactive));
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

/// 显示错误提示。输入：用户可见文案。交互模式下阻塞直到用户确认。
pub fn show_error(mtm: MainThreadMarker, message: &str) {
    if !INTERACTIVE.with(Cell::get) {
        RECORDED.with(|list| list.borrow_mut().push(message.to_string()));
        return;
    }
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str("操作未完成"));
    alert.setInformativeText(&NSString::from_str(message));
    alert.setAlertStyle(NSAlertStyle::Warning);
    alert.runModal();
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
