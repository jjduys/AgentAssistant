//! 门面·设置（任务单 08）：对应原版 `--self-test` 的设置全部断言，另加 Swift 版 JSON 互通、
//! 应用设置的校验与生效、窗口录入的快捷键组合规则。设置文件只写在测试自己的临时数据根。

use std::fs;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use agentassistant_core::assistant::{
    ClipboardSnapshot, SHORTCUT_CONFLICT_MESSAGE, SHORTCUT_TAKEN_MESSAGE,
};
use agentassistant_core::settings::{
    retention_options, AppSettings, KeyboardShortcut, MOD_COMMAND, MOD_CONTROL, MOD_OPTION,
    MOD_SHIFT,
};
use agentassistant_core::shelf_policy::TriggerCorner;
use agentassistant_core::testing::{fake_ports, FakeClock, FakeHotkeyProbe, TempDir};
use agentassistant_core::{Assistant, DataRoot};
use serde_json::{json, Value};

/// Swift 版保存的设置值（行为清单 §4 的样例）。
const SWIFT_SAMPLE: &str = r#"{"shelfShortcut":{"keyCode":49,"modifiers":6144,"keyLabel":"Space"},"latestShortcut":{"keyCode":36,"modifiers":6144,"keyLabel":"Return"},"triggerCorner":"topLeft","clipboardShortcut":{"keyCode":9,"modifiers":6144,"keyLabel":"V"},"recordsClipboard":true,"clipboardRetentionDays":3}"#;
/// 旧版（无剪贴板三键）：展开/收起 ⌃⌥Space，最近文件 ⌃⌘Q，触发角左下。（原版 `SelfTests.swift:84`）
const LEGACY: &str = r#"{"shelfShortcut":{"keyCode":49,"modifiers":6144,"keyLabel":"Space"},"latestShortcut":{"keyCode":12,"modifiers":4352,"keyLabel":"Q"},"triggerCorner":"bottomLeft"}"#;

struct Fixture {
    _tmp: TempDir,
    root: DataRoot,
    clock: Arc<FakeClock>,
    probe: Rc<FakeHotkeyProbe>,
}

impl Fixture {
    fn new() -> Self {
        let tmp = TempDir::new("settings");
        let root = DataRoot::new(tmp.path().join("root"));
        Self {
            _tmp: tmp,
            root,
            clock: Arc::new(FakeClock::default()),
            probe: Rc::new(FakeHotkeyProbe::default()),
        }
    }

    fn open(&self) -> Assistant {
        let mut ports = fake_ports();
        ports.clock = self.clock.clone();
        ports.hotkeys = self.probe.clone();
        Assistant::open(self.root.clone(), ports).unwrap()
    }

    /// 直接写 settings.json（模拟旧版或外部写入的文件）。
    fn write_file(&self, text: &str) {
        fs::create_dir_all(self.root.path()).unwrap();
        fs::write(self.root.settings_file(), text).unwrap();
    }

    fn file_json(&self) -> Value {
        serde_json::from_slice(&fs::read(self.root.settings_file()).unwrap()).unwrap()
    }

    fn loaded(&self, text: &str) -> AppSettings {
        self.write_file(text);
        self.open().settings().clone()
    }
}

fn shortcut(code: u32, modifiers: u32, label: &str) -> KeyboardShortcut {
    KeyboardShortcut {
        key_code: code,
        modifiers,
        key_label: label.to_string(),
    }
}

#[test]
fn defaults_when_no_settings_file() {
    let f = Fixture::new();
    let a = f.open();
    assert_eq!(*a.settings(), AppSettings::default());
    let s = a.settings();
    assert_eq!(s.shelf_shortcut.display(), "⌃⌥Space");
    assert_eq!(s.latest_shortcut.display(), "⌃⌥Return");
    assert_eq!(s.clipboard_shortcut.display(), "⌃⌥V");
    assert_eq!(s.trigger_corner, TriggerCorner::TopLeft);
    assert!(s.records_clipboard);
    assert_eq!(s.clipboard_retention_days, 3);
    assert_eq!(a.trigger_corner(), TriggerCorner::TopLeft);
}

#[test]
fn corrupt_or_unreadable_file_falls_back_to_defaults() {
    let f = Fixture::new();
    for text in ["", "不是 JSON", "[]", "{}", r#"{"shelfShortcut":1}"#] {
        assert_eq!(f.loaded(text), AppSettings::default(), "输入：{text}");
    }
    // 类型不符与未知触发角也整体回落，而不是只丢一项。
    let bad_corner = SWIFT_SAMPLE.replace("topLeft", "center");
    assert_eq!(f.loaded(&bad_corner), AppSettings::default());
    let bad_bool = SWIFT_SAMPLE.replace("\"recordsClipboard\":true", "\"recordsClipboard\":1");
    assert_eq!(f.loaded(&bad_bool), AppSettings::default());
}

#[test]
fn preserves_settings_saved_by_the_swift_version() {
    let f = Fixture::new();
    let text = r#"{"shelfShortcut":{"keyCode":49,"modifiers":6144,"keyLabel":"Space"},"latestShortcut":{"keyCode":12,"modifiers":4352,"keyLabel":"Q"},"triggerCorner":"bottomRight","clipboardShortcut":{"keyCode":9,"modifiers":6144,"keyLabel":"V"},"recordsClipboard":true,"clipboardRetentionDays":3}"#;
    let loaded = f.loaded(text);
    assert_eq!(loaded.trigger_corner, TriggerCorner::BottomRight);
    assert_eq!(loaded.latest_shortcut, shortcut(12, 4352, "Q"));
    // 启动时触发角已下发给吊栏。
    assert_eq!(f.open().trigger_corner(), TriggerCorner::BottomRight);
}

#[test]
fn legacy_settings_gain_clipboard_defaults() {
    let f = Fixture::new();
    let m = f.loaded(LEGACY);
    assert_eq!(m.trigger_corner, TriggerCorner::BottomLeft);
    assert_eq!(m.latest_shortcut.key_label, "Q");
    assert_eq!(m.clipboard_shortcut, KeyboardShortcut::clipboard());
    assert!(m.records_clipboard);
    assert_eq!(m.clipboard_retention_days, 3);
}

#[test]
fn duplicate_or_invalid_main_shortcuts_fall_back_to_all_defaults() {
    let f = Fixture::new();
    // 展开/收起与最近文件相同：整体回落默认（连触发角也回到左上）。
    let same = r#"{"shelfShortcut":{"keyCode":49,"modifiers":6144,"keyLabel":"Space"},"latestShortcut":{"keyCode":49,"modifiers":6144,"keyLabel":"Space"},"triggerCorner":"bottomRight"}"#;
    assert_eq!(f.loaded(same), AppSettings::default());
    // 仅 Shift 修饰不合法。
    let only_shift = SWIFT_SAMPLE.replacen("\"modifiers\":6144", "\"modifiers\":512", 1);
    assert_eq!(f.loaded(&only_shift), AppSettings::default());
    // 键码越界不合法。
    let big_code = SWIFT_SAMPLE.replacen("\"keyCode\":49", "\"keyCode\":200", 1);
    assert_eq!(f.loaded(&big_code), AppSettings::default());
}

#[test]
fn conflict_detection() {
    let mut s = AppSettings::default();
    assert!(!s.any_shortcut_conflict());
    s.clipboard_shortcut = s.latest_shortcut.clone();
    assert!(s.clipboard_shortcut_conflicts() && s.any_shortcut_conflict());
    let mut t = AppSettings::default();
    t.latest_shortcut = t.shelf_shortcut.clone();
    assert!(t.shortcuts_conflict());
    // 比较按键码与修饰位，不看键名。
    let u = AppSettings {
        latest_shortcut: shortcut(49, 6144, "空格"),
        ..AppSettings::default()
    };
    assert!(u.shortcuts_conflict());
}

#[test]
fn invalid_clipboard_shortcut_resets_to_default() {
    let f = Fixture::new();
    let text = SWIFT_SAMPLE.replace(
        r#""clipboardShortcut":{"keyCode":9,"modifiers":6144,"keyLabel":"V"}"#,
        r#""clipboardShortcut":{"keyCode":9,"modifiers":512,"keyLabel":"V"}"#,
    );
    assert_eq!(
        f.loaded(&text).clipboard_shortcut,
        KeyboardShortcut::clipboard()
    );
}

#[test]
fn clipboard_default_yields_to_an_existing_shortcut() {
    let f = Fixture::new();
    // 展开/收起已经用了 ⌃⌥V，剪贴板快捷键也是 ⌃⌥V：改为 ⌃⌥⇧V。
    let text = r#"{"shelfShortcut":{"keyCode":9,"modifiers":6144,"keyLabel":"V"},"latestShortcut":{"keyCode":36,"modifiers":6144,"keyLabel":"Return"},"triggerCorner":"topLeft","clipboardShortcut":{"keyCode":9,"modifiers":6144,"keyLabel":"V"}}"#;
    let fixed = f.loaded(text);
    assert_eq!(fixed.shelf_shortcut, KeyboardShortcut::clipboard());
    assert_eq!(
        fixed.clipboard_shortcut,
        shortcut(9, MOD_CONTROL | MOD_OPTION | MOD_SHIFT, "V")
    );
    assert_eq!(fixed.clipboard_shortcut.display(), "⌃⌥⇧V");
    assert!(!fixed.any_shortcut_conflict());
}

#[test]
fn retention_days_clamp_and_recording_toggle_load() {
    let f = Fixture::new();
    let text = SWIFT_SAMPLE
        .replace(
            "\"clipboardRetentionDays\":3",
            "\"clipboardRetentionDays\":99",
        )
        .replace("\"recordsClipboard\":true", "\"recordsClipboard\":false");
    let s = f.loaded(&text);
    assert_eq!(s.clipboard_retention_days, 30);
    assert!(!s.records_clipboard);
    let a = f.open();
    assert_eq!(a.clipboard_retention_days(), 30);
    assert!(!a.records_clipboard());
    for (raw, expected) in [(0, 1), (-5, 1), (1, 1), (30, 30), (31, 30)] {
        let text = SWIFT_SAMPLE.replace(
            "\"clipboardRetentionDays\":3",
            &format!("\"clipboardRetentionDays\":{raw}"),
        );
        assert_eq!(f.loaded(&text).clipboard_retention_days, expected, "{raw}");
    }
}

#[test]
fn swift_json_round_trips_unchanged() {
    let f = Fixture::new();
    f.write_file(SWIFT_SAMPLE);
    let mut a2 = f.open();
    // 读入再写出：值与 Swift 样例一致（键序不影响）。
    a2.apply_settings(a2.settings().clone()).unwrap();
    let expected: Value = serde_json::from_str(SWIFT_SAMPLE).unwrap();
    assert_eq!(f.file_json(), expected);
    // 直接序列化也一致，并能被再次读回。
    let reparsed = AppSettings::from_json(a2.settings().to_json().as_bytes());
    assert_eq!(&reparsed, a2.settings());
}

#[test]
fn apply_persists_and_reloads_after_restart() {
    let f = Fixture::new();
    let mut a = f.open();
    let mut value = a.settings().clone();
    value.trigger_corner = TriggerCorner::BottomRight;
    value.latest_shortcut = shortcut(12, MOD_CONTROL | MOD_COMMAND, "Q");
    value.clipboard_retention_days = 7;
    value.records_clipboard = false;
    a.apply_settings(value.clone()).unwrap();

    assert_eq!(*a.settings(), value);
    // 立即生效：触发角、保留天数、记录开关。
    assert_eq!(a.trigger_corner(), TriggerCorner::BottomRight);
    assert_eq!(a.clipboard_retention_days(), 7);
    assert!(!a.records_clipboard());
    // 写盘内容与键名、取值符合 Swift 格式。
    assert_eq!(
        f.file_json(),
        json!({
            "shelfShortcut": {"keyCode": 49, "modifiers": 6144, "keyLabel": "Space"},
            "latestShortcut": {"keyCode": 12, "modifiers": 4352, "keyLabel": "Q"},
            "triggerCorner": "bottomRight",
            "clipboardShortcut": {"keyCode": 9, "modifiers": 6144, "keyLabel": "V"},
            "recordsClipboard": false,
            "clipboardRetentionDays": 7
        })
    );
    // 重启后读回相同。
    let b = f.open();
    assert_eq!(*b.settings(), value);
    assert_eq!(b.trigger_corner(), TriggerCorner::BottomRight);
}

#[test]
fn apply_rejects_duplicate_shortcuts_and_changes_nothing() {
    let f = Fixture::new();
    let mut a = f.open();
    let before = a.settings().clone();
    let mut value = before.clone();
    value.latest_shortcut = value.shelf_shortcut.clone();
    value.trigger_corner = TriggerCorner::BottomRight;
    let error = a.apply_settings(value).unwrap_err();
    assert_eq!(error.to_string(), SHORTCUT_CONFLICT_MESSAGE);
    assert_eq!(error.to_string(), "不同功能不能使用相同的快捷键。");
    assert_eq!(*a.settings(), before);
    assert_eq!(a.trigger_corner(), TriggerCorner::TopLeft);
    assert!(!f.root.settings_file().exists(), "被拒绝时不写盘");

    // 剪贴板快捷键与其他功能重复同样被拒。
    let mut value = before.clone();
    value.clipboard_shortcut = value.latest_shortcut.clone();
    assert_eq!(
        a.apply_settings(value).unwrap_err().to_string(),
        SHORTCUT_CONFLICT_MESSAGE
    );
}

#[test]
fn apply_rejects_shortcuts_taken_by_the_system() {
    let f = Fixture::new();
    let mut a = f.open();
    let taken = shortcut(38, MOD_CONTROL | MOD_COMMAND, "J");
    f.probe.occupy(taken.clone());
    let mut value = a.settings().clone();
    value.latest_shortcut = taken;
    value.trigger_corner = TriggerCorner::BottomLeft;
    let error = a.apply_settings(value.clone()).unwrap_err();
    assert_eq!(
        error.to_string(),
        "快捷键被系统或其他应用占用，请更换组合键。"
    );
    assert_eq!(error.to_string(), SHORTCUT_TAKEN_MESSAGE);
    assert_eq!(*a.settings(), AppSettings::default());
    assert_eq!(a.trigger_corner(), TriggerCorner::TopLeft);
    assert!(!f.root.settings_file().exists());

    // 占用解除后同一份设置可保存。
    f.probe.release_all();
    a.apply_settings(value).unwrap();
    assert_eq!(a.trigger_corner(), TriggerCorner::BottomLeft);
}

#[test]
fn apply_rejects_invalid_shortcut() {
    let f = Fixture::new();
    let mut a = f.open();
    let mut value = a.settings().clone();
    value.latest_shortcut = shortcut(38, MOD_SHIFT, "J");
    assert!(a.apply_settings(value).is_err());
    assert_eq!(*a.settings(), AppSettings::default());
}

#[test]
fn apply_clamps_retention_days() {
    let f = Fixture::new();
    let mut a = f.open();
    let mut value = a.settings().clone();
    value.clipboard_retention_days = 99;
    a.apply_settings(value).unwrap();
    assert_eq!(a.settings().clipboard_retention_days, 30);
    assert_eq!(a.clipboard_retention_days(), 30);
}

#[test]
fn shortening_retention_prunes_clipboard_history_immediately() {
    let f = Fixture::new();
    let mut a = f.open();
    let mut count = 10;
    let mut copy = |a: &mut Assistant, text: &str| {
        count += 1;
        let snapshot = ClipboardSnapshot {
            change_count: count,
            types: vec!["public.utf8-plain-text".into()],
            text: Some(text.to_string()),
            source_bundle_id: Some("com.apple.Notes".into()),
            source_path: None,
        };
        a.observe_clipboard(&snapshot).unwrap()
    };
    copy(&mut a, "基线");
    copy(&mut a, "两天前的内容");
    f.clock.advance(Duration::from_secs(2 * 86_400));
    copy(&mut a, "刚复制的内容");
    assert_eq!(a.clipboard_entries().len(), 2);

    let mut value = a.settings().clone();
    value.clipboard_retention_days = 1;
    let rewritten = a.apply_settings(value).unwrap();
    assert!(rewritten, "清理改写了历史文件");
    assert_eq!(a.clipboard_entries().len(), 1);
    let markdown = fs::read_to_string(f.root.files_dir().join("剪贴板历史.md")).unwrap();
    assert!(markdown.contains("刚复制的内容") && !markdown.contains("两天前的内容"));
}

#[test]
fn turning_recording_off_stops_recording_and_back_on_restarts_the_baseline() {
    let f = Fixture::new();
    let mut a = f.open();
    let mut count = 10;
    let mut copy = |a: &mut Assistant, text: &str| {
        count += 1;
        let snapshot = ClipboardSnapshot {
            change_count: count,
            types: vec!["public.utf8-plain-text".into()],
            text: Some(text.to_string()),
            source_bundle_id: None,
            source_path: None,
        };
        a.observe_clipboard(&snapshot).unwrap()
    };
    copy(&mut a, "基线");
    let mut off = a.settings().clone();
    off.records_clipboard = false;
    a.apply_settings(off.clone()).unwrap();
    assert!(!copy(&mut a, "关闭期间复制"));
    assert!(a.clipboard_entries().is_empty());

    let mut on = off;
    on.records_clipboard = true;
    a.apply_settings(on).unwrap();
    // 重新开启后的第一个快照只当基线（等价于原版重建监视器）。
    assert!(!copy(&mut a, "开启时已在剪贴板里"));
    assert!(copy(&mut a, "开启后复制"));
    assert_eq!(a.clipboard_entries().len(), 1);
}

#[test]
fn retention_options_merge_the_current_value() {
    assert_eq!(retention_options(3), vec![1, 2, 3, 5, 7, 14, 30]);
    assert_eq!(retention_options(10), vec![1, 2, 3, 5, 7, 10, 14, 30]);
    assert_eq!(retention_options(30), vec![1, 2, 3, 5, 7, 14, 30]);
}

#[test]
fn shortcut_display_and_validity() {
    let all = shortcut(0, MOD_CONTROL | MOD_OPTION | MOD_SHIFT | MOD_COMMAND, "A");
    assert_eq!(all.display(), "⌃⌥⇧⌘A");
    assert_eq!(shortcut(49, MOD_COMMAND, "Space").display(), "⌘Space");
    assert!(KeyboardShortcut::shelf().is_valid());
    assert!(!shortcut(49, MOD_SHIFT, "Space").is_valid());
    assert!(!shortcut(49, 0, "Space").is_valid());
    assert!(!shortcut(49, MOD_CONTROL, "").is_valid());
    assert!(!shortcut(128, MOD_CONTROL, "X").is_valid());
    assert!(!shortcut(49, MOD_CONTROL | 1, "Space").is_valid());
}

#[test]
fn capture_builds_shortcuts_from_key_presses() {
    // ⌃⌘J（键码 38）：键名取按键字符大写。
    let j = KeyboardShortcut::capture(38, MOD_CONTROL | MOD_COMMAND, Some("j")).unwrap();
    assert_eq!(
        (j.key_code, j.modifiers, j.display().as_str()),
        (38, 4352, "⌃⌘J")
    );
    // 固定名称表优先于字符。
    let space = KeyboardShortcut::capture(49, MOD_CONTROL, Some(" ")).unwrap();
    assert_eq!(space.key_label, "Space");
    assert_eq!(
        KeyboardShortcut::capture(122, MOD_OPTION, None)
            .unwrap()
            .key_label,
        "F1"
    );
    // 无效组合：仅 Shift、无修饰、没有键名可用。
    assert!(KeyboardShortcut::capture(38, MOD_SHIFT, Some("j")).is_none());
    assert!(KeyboardShortcut::capture(38, 0, Some("j")).is_none());
    assert!(KeyboardShortcut::capture(38, MOD_CONTROL, None).is_none());
    assert!(KeyboardShortcut::capture(38, MOD_CONTROL, Some("")).is_none());
}

#[test]
fn trigger_corner_raw_values_match_swift() {
    for (corner, raw) in [
        (TriggerCorner::TopLeft, "topLeft"),
        (TriggerCorner::TopRight, "topRight"),
        (TriggerCorner::BottomLeft, "bottomLeft"),
        (TriggerCorner::BottomRight, "bottomRight"),
    ] {
        assert_eq!(corner.raw_value(), raw);
        assert_eq!(TriggerCorner::from_raw_value(raw), Some(corner));
    }
    assert_eq!(TriggerCorner::from_raw_value("center"), None);
}
