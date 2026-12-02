//! “关于”对话框（任务单 10，原版 `App.swift:250-272`）。
//!
//! 文案由核心 `Assistant::about_info` 组装；本文件只取版本号与构建号（Info.plist，没有包时回落到
//! Cargo 版本与 `dev`）、快捷键注册状态，弹出模态提示框，并在显示期间阻止触发角展开吊栏
//! （`TriggerBlock::About`）。显示前先收起吊栏。e2e（非交互）下不弹窗，文案记在
//! [`crate::dialogs::take_recorded_info`]。

use agentassistant_core::assistant::HotkeyAvailability;
use objc2_foundation::{NSBundle, NSString};

use crate::app::{actions, App};
use crate::dialogs;
use crate::hotkeys::HotkeyRole;
use crate::trigger::TriggerBlock;

/// “关于”对话框的外壳状态（目前无状态；窗口为模态，显示期间不会重入）。
#[derive(Default)]
pub struct About {}

/// 版本号与构建号：优先取 Info.plist 的 `CFBundleShortVersionString` / `CFBundleVersion`。
pub fn bundle_versions() -> (String, String) {
    let read = |key: &str| {
        NSBundle::mainBundle()
            .objectForInfoDictionaryKey(&NSString::from_str(key))
            .and_then(|value| value.downcast::<NSString>().ok())
            .map(|text| text.to_string())
    };
    (
        read("CFBundleShortVersionString").unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string()),
        read("CFBundleVersion").unwrap_or_else(|| "dev".to_string()),
    )
}

/// 动作：显示“关于”（右键菜单、主菜单）。输入：应用。
pub fn show(app: &mut App) {
    actions::hide_shelf(app);
    let (version, build) = bundle_versions();
    let info = app.assistant.about_info(
        &version,
        &build,
        HotkeyAvailability {
            shelf: app.hotkeys.is_registered(HotkeyRole::Shelf),
            latest: app.hotkeys.is_registered(HotkeyRole::Latest),
            clipboard: app.hotkeys.is_registered(HotkeyRole::Clipboard),
        },
    );
    app.trigger.set_block(TriggerBlock::About, true);
    // 模态在 with_app 借用之外显示（模态期间事件泵照常运行），关闭后再解除触发角屏蔽。
    dialogs::modal_flow(
        app,
        move |mtm| dialogs::show_info(mtm, &info.title, &info.body),
        |app, ()| app.trigger.set_block(TriggerBlock::About, false),
    );
}
