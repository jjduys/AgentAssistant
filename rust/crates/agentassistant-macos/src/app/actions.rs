//! 应用级动作：菜单项、快捷键、托盘点击共同调用的入口。签名统一为 `fn(&mut App)`，
//! 以便直接挂到菜单动作表与快捷键表。功能专属的动作写在各自功能模块里。

use objc2_app_kit::NSApplication;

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

/// 退出应用（“退出 AgentAssistant”）。
pub fn quit(app: &mut App) {
    NSApplication::sharedApplication(app.mtm).terminate(None);
}
