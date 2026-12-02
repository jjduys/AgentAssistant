//! 对话框：错误提示（标题“操作未完成”，警告样式，见行为清单 `Models.swift:191-194`）。
//! 任务单 03 在此加名称输入框与导入面板。
//!
//! 非交互模式（`--e2e`）下不弹任何模态窗口，改为记录文案，e2e 用 [`take_recorded`] 断言。

use std::cell::{Cell, RefCell};

use objc2::MainThreadMarker;
use objc2_app_kit::{NSAlert, NSAlertStyle};
use objc2_foundation::NSString;

thread_local! {
    static INTERACTIVE: Cell<bool> = const { Cell::new(true) };
    static RECORDED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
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
