//! 应用级动作：菜单项、快捷键、托盘点击共同调用的入口。签名统一为 `fn(&mut App)`，
//! 以便直接挂到菜单动作表与快捷键表。功能专属的动作写在各自功能模块里。

use objc2_app_kit::{NSApplication, NSWorkspace};
use objc2_foundation::{NSString, NSURL};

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
            app.shelf.present(frame, &view);
        }
        Err(error) => dialogs::show_error(app.mtm, &error.to_string()),
    }
}

/// 收起吊栏。
pub fn hide_shelf(app: &mut App) {
    app.shelf.hide();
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
/// （系统退出会再次询问应用委托，那时 App 正被占用，委托答复 TerminateLater，借用释放后重检再答复系统。）
pub fn quit(app: &mut App) {
    if check_quit(app) == QuitCheck::Allowed {
        NSApplication::sharedApplication(app.mtm).terminate(None);
    }
}

/// 打开存储目录（右键菜单“打开存储目录”）：交给访达打开。
pub fn reveal_store(app: &mut App) {
    let dir = app.assistant.data_root().files_dir();
    let url = NSURL::fileURLWithPath(&NSString::from_str(&dir.to_string_lossy()));
    NSWorkspace::sharedWorkspace().openURL(&url);
}
