//! 应用级动作：菜单项、快捷键、托盘点击共同调用的入口。签名统一为 `fn(&mut App)`，
//! 以便直接挂到菜单动作表与快捷键表。功能专属的动作写在各自功能模块里。

use objc2_app_kit::{NSApplication, NSRunningApplication, NSWorkspace};
use objc2_foundation::{NSString, NSURL};

use agentassistant_core::shelf_policy::{Rect, ShelfView};

use super::App;
use crate::dialogs;

/// 展开或收起吊栏（菜单栏左键、⌃⌥Space）。
pub fn toggle_shelf(app: &mut App) {
    if app.shelf.is_visible() {
        hide_shelf(app);
    } else {
        show_shelf(app);
    }
}

/// 从核心取吊栏卡片与位置并展开吊栏；读取失败时提示错误。
pub fn show_shelf(app: &mut App) {
    match app.assistant.shelf_view() {
        Ok(view) => {
            let frame = app
                .assistant
                .shelf_frame(crate::shelf::visible_frame(app.mtm));
            present_shelf(app, frame, &view);
        }
        Err(error) => dialogs::show_error(app.mtm, &error.to_string()),
    }
}

/// 按展开前的键盘焦点展开吊栏（快捷键、菜单栏图标、触发角共用，规格 v1.6）：
/// 本应用持有键盘焦点的编辑窗口正在组字时，吊栏照常显示但不成为 key 窗口；其余情况成为 key。
/// 记下该编辑窗口，供收起时归还键盘焦点（[`hide_shelf`]）。输入：吊栏窗口位置与卡片视图。
pub fn present_shelf(app: &mut App, frame: Rect, view: &ShelfView) {
    let (editor, composing) = match app.editors.key_editor(app.mtm) {
        Some((window, composing)) => (Some(window), composing),
        None => (None, false),
    };
    app.shelf.present(frame, view, !composing, editor);
}

/// 收起吊栏（自动收起、Esc、外部点击、快捷键、菜单栏图标共用）。吊栏从 key 状态收起、展开前键盘焦点
/// 在本应用某个编辑窗口上且该窗口仍开着时，把 key 还给它（规格 v1.6）；只在本应用仍是系统前台应用时
/// 归还，绝不因此激活本应用。
pub fn hide_shelf(app: &mut App) {
    let Some(window) = app.shelf.hide_returning_key() else {
        return;
    };
    let still_open = app.editors.owns(&window) && window.isVisible();
    let frontmost = NSRunningApplication::currentApplication().isActive();
    crate::input_trace::trace("shelf.return-key", || {
        format!("open={still_open} frontmost={frontmost}")
    });
    if still_open && frontmost {
        window.makeKeyWindow();
    }
}

/// 退出检查的结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuitCheck {
    /// 可以退出。
    Allowed,
    /// 永不睡眠切换进行中：静默取消退出（原版 `App.swift:274`）。
    SleepBusy,
    /// 有编辑窗口保存失败：已提示“有文件保存失败，已取消退出。”并取消退出。
    SaveFailed,
}

/// 退出保护（原版 `applicationShouldTerminate`）：睡眠切换中取消；其次强制保存全部编辑窗口，
/// 任一失败则提示并取消。输入：应用。输出：是否允许退出。应用委托与 [`quit`] 共用。
pub fn check_quit(app: &mut App) -> QuitCheck {
    if app.assistant.sleep_is_working() {
        return QuitCheck::SleepBusy;
    }
    if !app.editors.flush_all(&mut app.assistant) {
        dialogs::show_error(app.mtm, "有文件保存失败，已取消退出。");
        return QuitCheck::SaveFailed;
    }
    QuitCheck::Allowed
}

/// 退出应用（右键菜单“退出 AgentAssistant”）：先做退出检查，通过才请求系统退出。
///
/// 请求退出必须放到借用之外（审查 N1）：本动作由事件泵 tick 在 App 借用内调用，若就地 `terminate:`，
/// 应用委托借不到 App 只能答复 TerminateLater，而 `terminate:` 会在模态运行循环里同步等待答复、
/// 借用永不释放；tick 定时器正处在自己的回调里，不会再触发，延后重检也就永远不执行——应用卡死。
/// 改为登记延后任务：tick 释放借用后再 `terminate:`，委托借到 App 按退出保护重检并当场答复。
pub fn quit(app: &mut App) {
    if check_quit(app) == QuitCheck::Allowed {
        let mtm = app.mtm;
        super::defer(move || NSApplication::sharedApplication(mtm).terminate(None));
    }
}

/// 打开存储目录（右键菜单“打开存储目录”）：交给访达打开。
pub fn reveal_store(app: &mut App) {
    let dir = app.assistant.data_root().files_dir();
    let url = NSURL::fileURLWithPath(&NSString::from_str(&dir.to_string_lossy()));
    NSWorkspace::sharedWorkspace().openURL(&url);
}
