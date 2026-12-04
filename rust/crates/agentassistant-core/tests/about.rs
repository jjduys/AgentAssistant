//! 门面·关于信息（任务单 10）：文案逐行对照原版 `App.swift:250-272`，标题另带 Rust 版标识。

use agentassistant_core::assistant::HotkeyAvailability;
use agentassistant_core::settings::AppSettings;
use agentassistant_core::shelf_policy::TriggerCorner;
use agentassistant_core::testing::{fake_ports, TempDir};
use agentassistant_core::{Assistant, DataRoot};

fn all(available: bool) -> HotkeyAvailability {
    HotkeyAvailability {
        shelf: available,
        latest: available,
        clipboard: available,
    }
}

#[test]
fn title_carries_rust_marker_version_and_build() {
    let tmp = TempDir::new("about-title");
    let a = Assistant::open(DataRoot::new(tmp.path().to_path_buf()), fake_ports()).unwrap();
    let info = a.about_info("0.1.0", "7", all(true));
    assert_eq!(info.title, "AgentAssistant（Rust 版）0.1.0（构建 7）");
}

#[test]
fn body_lists_corner_shortcuts_clipboard_screenshot_and_storage() {
    let tmp = TempDir::new("about-body");
    let root = DataRoot::new(tmp.path().to_path_buf());
    let a = Assistant::open(root.clone(), fake_ports()).unwrap();
    let body = a.about_info("1", "1", all(true)).body;
    let expected = format!(
        "临时编辑中心\n\n鼠标移入屏幕左上角展开吊栏。\n停留时保持显示，离开后 3 秒收起。\n\n\
         展开 / 收起：⌃⌥Space · 可用\n打开最近文件：⌃⌥Return · 可用\n\
         剪贴板历史：⌃⌥V · 可用（记录已开启，保留 3 天）\n可在设置中修改快捷键和触发位置。\n\n\
         截图监听：{}\n\n存储目录：{}",
        a.screenshot_status(),
        root.files_dir().display()
    );
    assert_eq!(body, expected);
}

#[test]
fn unavailable_hotkeys_are_marked_individually() {
    let tmp = TempDir::new("about-unavail");
    let a = Assistant::open(DataRoot::new(tmp.path().to_path_buf()), fake_ports()).unwrap();
    let body = a
        .about_info(
            "1",
            "1",
            HotkeyAvailability {
                shelf: false,
                latest: true,
                clipboard: false,
            },
        )
        .body;
    assert!(body.contains("展开 / 收起：⌃⌥Space · 不可用（设置中暂停，或已被占用）\n"));
    assert!(body.contains("打开最近文件：⌃⌥Return · 可用\n"));
    assert!(body
        .contains("剪贴板历史：⌃⌥V · 不可用（设置中暂停，或已被占用）（记录已开启，保留 3 天）\n"));
}

#[test]
fn reflects_changed_settings() {
    let tmp = TempDir::new("about-settings");
    let mut a = Assistant::open(DataRoot::new(tmp.path().to_path_buf()), fake_ports()).unwrap();
    let mut value: AppSettings = a.settings().clone();
    value.trigger_corner = TriggerCorner::BottomRight;
    value.records_clipboard = false;
    a.apply_settings(value).unwrap();
    let body = a.about_info("1", "1", all(true)).body;
    assert!(body.contains("鼠标移入屏幕右下角展开吊栏。"));
    assert!(body.contains("（记录已关闭）"));
    assert!(!body.contains("保留 3 天"));
}
