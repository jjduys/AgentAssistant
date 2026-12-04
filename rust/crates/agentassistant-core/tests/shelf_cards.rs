//! 门面·吊栏卡片：近期文件（3 天）、左旧右新、卡片视图模型（摘录、图片、剪贴板历史标记）、
//! 刷新签名、按触发角计算吊栏位置。系统时间用可控时钟，访问记录用 Swift 版格式的样例文件播种。

use std::fs;
use std::time::{Duration, SystemTime};

use agentassistant_core::ports::{Clock, Ports};
use agentassistant_core::shelf_policy::{Rect, TriggerCorner, EMPTY_TEXT, EXCERPT_BYTES};
use agentassistant_core::store::{apple_seconds, SHELF_RETENTION};
use agentassistant_core::testing::{fake_ports, FakeClock, TempDir};
use agentassistant_core::{Assistant, DataRoot};
use std::sync::Arc;

/// 固定“现在”：与 FakeClock 默认时刻一致。
fn now() -> SystemTime {
    FakeClock::default().now()
}

struct Fixture {
    _tmp: TempDir,
    root: DataRoot,
}

impl Fixture {
    fn new(label: &str) -> Self {
        let tmp = TempDir::new(label);
        let root = DataRoot::new(tmp.path().to_path_buf());
        fs::create_dir_all(root.files_dir()).unwrap();
        Self { _tmp: tmp, root }
    }

    fn write(&self, name: &str, contents: impl AsRef<[u8]>) {
        fs::write(self.root.files_dir().join(name), contents).unwrap();
    }

    /// 以 Swift 版格式写 `.access-history.json`：(文件名, 距“现在”的秒数，负为过去)。
    fn seed_history(&self, entries: &[(&str, i64)]) {
        let body: Vec<String> = entries
            .iter()
            .map(|(name, offset)| {
                let t = if *offset >= 0 {
                    now() + Duration::from_secs(*offset as u64)
                } else {
                    now() - Duration::from_secs(offset.unsigned_abs())
                };
                format!("\"{name}\":{}", apple_seconds(t))
            })
            .collect();
        fs::write(
            self.root.files_dir().join(".access-history.json"),
            format!("{{{}}}", body.join(",")),
        )
        .unwrap();
    }

    fn open(&self) -> Assistant {
        let ports = Ports {
            clock: Arc::new(FakeClock::at(now())),
            ..fake_ports()
        };
        Assistant::open(self.root.clone(), ports).unwrap()
    }
}

fn card_names(assistant: &Assistant) -> Vec<String> {
    assistant
        .shelf_view()
        .unwrap()
        .cards
        .into_iter()
        .map(|c| c.name)
        .collect()
}

#[test]
fn ten_recent_files_and_one_expired_give_ten_cards_old_to_new_without_the_expired_one() {
    let fx = Fixture::new("cards-ten");
    let mut history = Vec::new();
    for i in 0..10 {
        fx.write(&format!("卡片-{i}.md"), format!("# {i}"));
        history.push((format!("卡片-{i}.md"), i - 10));
    }
    fx.write("过期.md", "old");
    let history: Vec<(&str, i64)> = history.iter().map(|(n, o)| (n.as_str(), *o)).collect();
    let mut all = history.clone();
    all.push(("过期.md", -(SHELF_RETENTION.as_secs() as i64) - 60));
    fx.seed_history(&all);

    let assistant = fx.open();
    let names = card_names(&assistant);

    let expected: Vec<String> = (0..10).map(|i| format!("卡片-{i}.md")).collect();
    assert_eq!(names, expected);
    assert!(
        fx.root.files_dir().join("过期.md").exists(),
        "过期文件仍在磁盘"
    );
}

#[test]
fn empty_shelf_has_no_cards_and_a_stable_empty_signature() {
    let fx = Fixture::new("cards-empty");
    let assistant = fx.open();

    let view = assistant.shelf_view().unwrap();

    assert!(view.cards.is_empty());
    assert_eq!(view.signature, "");
    assert_eq!(EMPTY_TEXT, "拖入文件，或按 ⌘V 粘贴");
}

#[test]
fn card_carries_name_access_time_and_text_excerpt_of_the_first_1800_bytes() {
    let fx = Fixture::new("cards-excerpt");
    let body = "中".repeat(1000); // 3000 字节；1800 字节恰好落在字符边界
    fx.write("长文.md", &body);
    fx.write("短.txt", "短内容");
    fx.seed_history(&[("长文.md", -10), ("短.txt", -5)]);
    let assistant = fx.open();

    let cards = assistant.shelf_view().unwrap().cards;

    assert_eq!(cards[0].name, "长文.md");
    assert_eq!(cards[0].excerpt.len(), EXCERPT_BYTES);
    assert_eq!(cards[0].excerpt, "中".repeat(600));
    assert_eq!(cards[1].excerpt, "短内容");
    assert_eq!(cards[1].last_accessed, now() - Duration::from_secs(5));
    assert!(!cards[0].is_image && !cards[0].is_clipboard_history);
    assert_eq!(cards[0].path, fx.root.files_dir().join("长文.md"));
}

#[test]
fn excerpt_cut_inside_a_multibyte_character_uses_replacement_characters() {
    let fx = Fixture::new("cards-cut");
    fx.write("切断.md", "a".to_string() + &"中".repeat(700)); // 1 + 2100 字节，1800 处落在字符中间
    fx.seed_history(&[("切断.md", -1)]);
    let assistant = fx.open();

    let excerpt = assistant.shelf_view().unwrap().cards.remove(0).excerpt;

    assert!(
        excerpt.starts_with('a') && excerpt.ends_with('\u{FFFD}'),
        "{excerpt:?}"
    );
}

#[test]
fn image_cards_have_no_excerpt_and_are_marked_as_images() {
    let fx = Fixture::new("cards-image");
    fx.write("图.PNG", [0x89, b'P', b'N', b'G']);
    fx.seed_history(&[("图.PNG", -1)]);
    let assistant = fx.open();

    let card = assistant.shelf_view().unwrap().cards.remove(0);

    assert!(card.is_image);
    assert_eq!(card.excerpt, "");
}

#[test]
fn clipboard_history_card_is_flagged_and_labelled() {
    let fx = Fixture::new("cards-clip");
    fx.write("剪贴板历史.md", "暂无记录。");
    fx.write("普通.md", "x");
    fx.seed_history(&[("剪贴板历史.md", -2), ("普通.md", -1)]);
    let assistant = fx.open();

    let cards = assistant.shelf_view().unwrap().cards;

    assert!(cards[0].is_clipboard_history && !cards[1].is_clipboard_history);
    assert_eq!(
        cards[0].tooltip,
        "剪贴板历史.md（剪贴板历史，自动记录复制的文字）\n点击打开 · 拖动到其他软件 · × 移至废纸篓"
    );
    assert_eq!(cards[0].accessibility_label, "剪贴板历史 剪贴板历史.md");
    assert_eq!(
        cards[1].tooltip,
        "普通.md\n点击打开 · 拖动到其他软件 · × 移至废纸篓"
    );
    assert_eq!(cards[1].accessibility_label, "普通.md");
}

#[test]
fn recording_access_moves_a_card_to_the_newest_end_and_changes_the_signature() {
    let fx = Fixture::new("cards-access");
    fx.write("a.md", "a");
    fx.write("b.md", "b");
    fx.seed_history(&[("a.md", -100), ("b.md", -50)]);
    let mut assistant = fx.open();
    let before = assistant.shelf_view().unwrap();
    assert_eq!(
        before
            .cards
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>(),
        ["a.md", "b.md"]
    );

    assistant.record_access_at("a.md", now()).unwrap();
    let after = assistant.shelf_view().unwrap();

    assert_eq!(
        after
            .cards
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>(),
        ["b.md", "a.md"]
    );
    assert_ne!(before.signature, after.signature);
}

#[test]
fn signature_is_stable_without_changes_and_changes_when_a_file_appears_or_is_edited() {
    let fx = Fixture::new("cards-signature");
    fx.write("a.md", "a");
    fx.seed_history(&[("a.md", -100)]);
    let assistant = fx.open();
    let first = assistant.shelf_view().unwrap().signature;
    assert_eq!(
        assistant.shelf_view().unwrap().signature,
        first,
        "无变化签名不变"
    );
    assert!(first.starts_with("a.md:"));

    fx.write("b.md", "b");
    let with_new = assistant.shelf_view().unwrap().signature;
    assert_ne!(with_new, first);

    let path = fx.root.files_dir().join("b.md");
    let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
    file.set_modified(SystemTime::now() + Duration::from_secs(5))
        .unwrap();
    assert_ne!(
        assistant.shelf_view().unwrap().signature,
        with_new,
        "修改时间变化签名应变"
    );
}

#[test]
fn shelf_frame_follows_the_trigger_corner_and_defaults_to_top_left() {
    let fx = Fixture::new("cards-frame");
    let mut assistant = fx.open();
    let visible = Rect {
        x: 0.0,
        y: 25.0,
        width: 1440.0,
        height: 850.0,
    };
    assert_eq!(assistant.trigger_corner(), TriggerCorner::TopLeft);

    let top = assistant.shelf_frame(visible);
    assistant.set_trigger_corner(TriggerCorner::BottomRight);
    let bottom = assistant.shelf_frame(visible);

    assert_eq!(
        (top.x, top.y, top.width, top.height),
        (10.0, 787.0, 1420.0, 84.0)
    );
    assert_eq!(
        (bottom.x, bottom.y, bottom.width, bottom.height),
        (10.0, 29.0, 1420.0, 84.0)
    );
}

// ───────── 任务单 16：⌃⌥Return 打开吊栏默认展示的最新卡片（用户故事 85）─────────

/// 足够宽、能放下 7 张卡片的吊栏宽度（卡片条可用宽度 = 吊栏宽 − 两侧折叠预留 76×2 − 添加按钮 40）。
const WIDE_SHELF: f64 = 1400.0;

#[test]
fn default_shown_cards_are_the_newest_seven_old_to_new_regardless_of_shelf_state() {
    let fx = Fixture::new("default-shown-nine");
    let mut history = Vec::new();
    for i in 1..=9 {
        fx.write(&format!("f{i}.md"), "x");
        history.push((format!("f{i}.md"), -100 + i as i64));
    }
    let entries: Vec<(&str, i64)> = history.iter().map(|(n, o)| (n.as_str(), *o)).collect();
    fx.seed_history(&entries);
    let assistant = fx.open();
    assert_eq!(
        assistant.shelf_default_shown(WIDE_SHELF).unwrap(),
        ["f3.md", "f4.md", "f5.md", "f6.md", "f7.md", "f8.md", "f9.md"]
    );
}

#[test]
fn default_shown_cards_follow_how_many_fit_and_are_empty_without_recent_files() {
    let fx = Fixture::new("default-shown-narrow");
    for name in ["a.md", "b.md", "c.md", "d.md"] {
        fx.write(name, "x");
    }
    fx.seed_history(&[("a.md", -40), ("b.md", -30), ("c.md", -20), ("d.md", -10)]);
    let assistant = fx.open();
    // 少于 7 张时全部默认展示。
    assert_eq!(
        assistant.shelf_default_shown(WIDE_SHELF).unwrap(),
        ["a.md", "b.md", "c.md", "d.md"]
    );
    // 吊栏窄到只放得下 2 张（可用宽 = 560 − 192 = 368：(368 − 16 + 24) / 136 = 2.76 → 2）：最新的 2 张。
    assert_eq!(
        assistant.shelf_default_shown(560.0).unwrap(),
        ["c.md", "d.md"]
    );

    let empty = Fixture::new("default-shown-empty");
    assert!(empty
        .open()
        .shelf_default_shown(WIDE_SHELF)
        .unwrap()
        .is_empty());
}
