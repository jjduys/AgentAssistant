//! 门面·剪贴板历史（任务单 07）：对应原版 `--self-test` 的剪贴板历史全部断言，
//! 另加首个快照基线、忽略规则、隐藏记录与 Swift 版格式互通、移出清空、保留天数。
//! 时间用可控时钟，文件读写在临时目录真实执行；不触碰通用剪贴板（快照由测试直接构造）。

use std::fs;
use std::sync::Arc;
use std::time::Duration;

use agentassistant_core::assistant::ClipboardSnapshot;
use agentassistant_core::clipboard::{fence_for, language_for, looks_like_code};
use agentassistant_core::ports::Clock;
use agentassistant_core::testing::{fake_ports, FakeClock, MemoryTrash, TempDir};
use agentassistant_core::{Assistant, DataRoot};

const NOTES: &str = "com.apple.Notes";
const XCODE: &str = "com.apple.dt.Xcode";
const TERMINAL: &str = "com.apple.Terminal";

struct Fixture {
    _tmp: TempDir,
    root: DataRoot,
    clock: Arc<FakeClock>,
    trash: Arc<MemoryTrash>,
    assistant: Assistant,
    change_count: i64,
}

impl Fixture {
    fn new() -> Self {
        let tmp = TempDir::new("clipboard");
        let root = DataRoot::new(tmp.path().join("root"));
        let clock = Arc::new(FakeClock::default());
        let trash = Arc::new(MemoryTrash::default());
        let assistant = Self::open(&root, &clock, &trash);
        let mut fixture = Self {
            _tmp: tmp,
            root,
            clock,
            trash,
            assistant,
            change_count: 100,
        };
        // 启动时剪贴板里已有的内容只当基线，不记录。
        let launch = fixture.snapshot("启动前就有的内容", NOTES, None);
        assert!(!fixture.assistant.observe_clipboard(&launch).unwrap());
        fixture
    }

    fn open(root: &DataRoot, clock: &Arc<FakeClock>, trash: &Arc<MemoryTrash>) -> Assistant {
        let mut ports = fake_ports();
        ports.clock = clock.clone();
        ports.trash = trash.clone();
        Assistant::open(root.clone(), ports).unwrap()
    }

    /// 模拟重启应用：同一数据根、同一时钟重新打开门面（基线重新开始）。
    fn restart(&mut self) {
        self.assistant = Self::open(&self.root, &self.clock, &self.trash);
        self.change_count += 1;
        let launch = self.snapshot("重启时已有", NOTES, None);
        assert!(!self.assistant.observe_clipboard(&launch).unwrap());
    }

    fn snapshot(&mut self, text: &str, bundle: &str, path: Option<&str>) -> ClipboardSnapshot {
        self.change_count += 1;
        ClipboardSnapshot {
            change_count: self.change_count,
            types: vec!["public.utf8-plain-text".into()],
            text: Some(text.to_string()),
            source_bundle_id: Some(bundle.to_string()),
            source_path: path.map(str::to_string),
        }
    }

    /// 复制一段文字（变化计数递增）。输出：展示文件是否写出。
    fn copy(&mut self, text: &str, bundle: &str, path: Option<&str>) -> bool {
        let snapshot = self.snapshot(text, bundle, path);
        self.assistant.observe_clipboard(&snapshot).unwrap()
    }

    fn history_path(&self) -> std::path::PathBuf {
        self.root.files_dir().join("剪贴板历史.md")
    }

    fn record_path(&self) -> std::path::PathBuf {
        self.root.files_dir().join(".clipboard-history.json")
    }

    fn markdown(&self) -> String {
        fs::read_to_string(self.history_path()).unwrap()
    }

    fn advance(&self, secs: u64) {
        self.clock.advance(Duration::from_secs(secs));
    }

    fn go_back(&self, secs: u64) {
        self.clock.set(self.clock.now() - Duration::from_secs(secs));
    }
}

#[test]
fn no_history_file_before_the_first_copy() {
    let f = Fixture::new();
    assert!(!f.history_path().exists());
    assert!(f.assistant.clipboard_entries().is_empty());
}

#[test]
fn history_shows_newest_first_with_original_formatting() {
    let mut f = Fixture::new();
    f.go_back(4 * 86_400);
    f.copy("旧内容", NOTES, Some("/Applications/Notes.app"));
    f.advance(4 * 86_400 - 60);
    f.copy(
        "  第一行\n    缩进保留\n\n**粗体**",
        NOTES,
        Some("/Applications/Notes.app"),
    );
    f.advance(60);
    f.copy(
        "let a = 1;\nprint(\"```\")\n",
        XCODE,
        Some("/Users/demo/project/main.swift"),
    );
    let text = f.markdown();

    assert!(text.starts_with(
        "# 剪贴板历史\n\n> 自动记录最近 3 天复制的文字（不含文件），最多保留 100 条，最新的排在最前。本文件由 AgentAssistant 自动生成。\n"
    ));
    assert!(!text.contains("旧内容"), "超过保留期的条目应被丢弃");
    assert!(
        text.find("let a = 1;").unwrap() < text.find("第一行").unwrap(),
        "最新的排在最前"
    );
    assert!(
        !text.contains("/Users/demo") && !text.contains("Notes.app"),
        "来源路径与应用名不写入文件"
    );
    assert!(
        text.contains("````swift\nlet a = 1;\nprint(\"```\")\n````\n"),
        "围栏应比内容里的反引号更长"
    );
    assert!(
        text.contains("\n\n  第一行\n    缩进保留\n\n**粗体**\n"),
        "普通文字原样保留"
    );
    // 默认时钟是 2026-11-14 10:15:00 UTC，偏移 0 时标题为该时刻。
    assert!(text.contains("### 2026-11-14 10:15:00\n\n````swift"));
    assert!(text.contains("\n---\n\n### 2026-11-14 10:14:00\n\n  第一行"));
}

#[test]
fn entry_header_uses_the_local_time_zone() {
    let mut f = Fixture::new();
    f.clock.set_utc_offset_secs(8 * 3600);
    f.copy("本地时间", NOTES, None);
    assert!(f.markdown().contains("### 2026-11-14 18:15:00\n"));
}

#[test]
fn history_file_appears_on_the_shelf_with_the_marker() {
    let mut f = Fixture::new();
    assert!(f.copy("第一条", NOTES, None));
    let view = f.assistant.shelf_view().unwrap();
    let card = view
        .cards
        .iter()
        .find(|c| c.name == "剪贴板历史.md")
        .expect("剪贴板历史应出现在吊栏");
    assert!(card.is_clipboard_history);
}

#[test]
fn copy_restores_an_aged_out_card_as_newest() {
    let mut f = Fixture::new();
    f.copy("第一条", NOTES, None);
    f.advance(10);
    // 之后有别的文件成为最新。
    fs::write(f.root.files_dir().join("later.txt"), "x").unwrap();
    f.assistant
        .record_access_at("later.txt", f.clock.now())
        .unwrap();
    f.advance(4 * 86_400);
    assert!(f.assistant.shelf_view().unwrap().cards.is_empty());
    f.copy("第二条", NOTES, None);
    let view = f.assistant.shelf_view().unwrap();
    assert_eq!(
        view.cards.last().unwrap().name,
        "剪贴板历史.md",
        "再次复制应让已过期的卡片重新可见"
    );
}

#[test]
fn same_second_copies_stay_newest_first_even_after_restart() {
    let mut f = Fixture::new();
    f.copy("第一次", NOTES, None);
    let snap = f.snapshot("第二次", NOTES, None);
    assert!(f.assistant.observe_clipboard(&snap).unwrap());
    assert!(!f.assistant.observe_clipboard(&snap).unwrap());
    let before = f.markdown();
    assert!(before.find("第一次").unwrap() > before.find("第二次").unwrap());
    f.restart();
    f.copy("第二次", NOTES, None);
    assert!(f
        .markdown()
        .ends_with(before.split_once("\n---\n").unwrap().1));
    assert_eq!(f.markdown().matches("第二次").count(), 2);
    assert_eq!(f.assistant.clipboard_entries().len(), 3);
}

#[test]
fn code_heuristic_cases() {
    assert_eq!(
        language_for("func a() {\n  return 1\n}", Some(NOTES), None),
        Some(String::new()),
        "未知来源的代码按启发式加围栏"
    );
    assert_eq!(
        language_for("这是一段普通文字。\n第二行。", Some(NOTES), None),
        None,
        "普通文字不加围栏"
    );
    assert_eq!(
        language_for(
            "ls -la",
            Some(TERMINAL),
            Some("/System/Applications/Utilities/Terminal.app")
        ),
        Some(String::new()),
        "终端复制加围栏"
    );
}

#[test]
fn code_language_sources() {
    assert_eq!(
        language_for("x", None, Some("/a/b/main.RS")).as_deref(),
        Some("rust"),
        "扩展名大小写不敏感"
    );
    assert_eq!(
        language_for("x", None, Some("/a/.swift")),
        None,
        "隐藏文件没有扩展名"
    );
    assert_eq!(
        language_for("x", Some("com.jetbrains.intellij"), None).as_deref(),
        Some("")
    );
    assert_eq!(language_for("x", Some(XCODE), None).as_deref(), Some(""));
    // 已含 Markdown 围栏的文字不再按启发式加围栏。
    assert_eq!(
        language_for("let a = 1;\nlet b = 2;\n```\n", Some(NOTES), None),
        None
    );
    assert!(looks_like_code("a;\nb;\nplain"));
    assert!(!looks_like_code("a;\nplain\nplain\nplain\nplain"));
    assert!(!looks_like_code("only one line;"));
}

#[test]
fn fence_is_longer_than_any_backtick_run() {
    assert_eq!(fence_for("无"), "```");
    assert_eq!(fence_for("a ``` b"), "````");
    assert_eq!(fence_for("`` ```` `"), "`````");
}

#[test]
fn history_survives_restart_and_shorter_retention_prunes_to_empty() {
    let mut f = Fixture::new();
    f.copy("let a = 1;\nprint(\"```\")\n", XCODE, Some("/p/main.swift"));
    f.advance(1);
    f.copy("普通", NOTES, None);
    f.restart();
    assert_eq!(f.assistant.clipboard_entries().len(), 2, "重启后条目保留");

    f.assistant.set_clipboard_retention_days(1);
    f.advance(2 * 86_400);
    assert!(f.assistant.prune_clipboard_history().unwrap());
    assert!(f.assistant.clipboard_entries().is_empty());
    let text = f.markdown();
    assert!(text.contains("暂无记录。"));
    assert!(text.contains("最近 1 天"));
}

#[test]
fn prune_rewrites_only_when_something_changed() {
    let mut f = Fixture::new();
    f.copy("一条", NOTES, None);
    assert!(
        !f.assistant.prune_clipboard_history().unwrap(),
        "无变化不重写"
    );
    fs::remove_file(f.history_path()).unwrap();
    assert!(
        f.assistant.prune_clipboard_history().unwrap(),
        "展示文件缺失且有记录时重写"
    );
    assert!(f.history_path().exists());
}

#[test]
fn startup_repairs_empty_and_legacy_views_without_changing_records() {
    let mut f = Fixture::new();
    f.copy("旧记录", NOTES, None);
    f.copy("新记录", NOTES, None);
    let expected = f.markdown();
    let records = fs::read(f.record_path()).unwrap();
    for stale in [
        String::new(),
        expected.replace("最新的排在最前", "新内容追加在末尾"),
    ] {
        fs::write(f.history_path(), stale).unwrap();
        f.restart();
        assert!(f.assistant.prune_clipboard_history().unwrap());
        assert_eq!(f.markdown(), expected);
        assert_eq!(fs::read(f.record_path()).unwrap(), records);
        assert!(!f.assistant.prune_clipboard_history().unwrap());
    }
}

#[test]
fn ensure_file_creates_an_empty_history_and_shows_it_on_the_shelf() {
    let mut f = Fixture::new();
    let name = f.assistant.ensure_clipboard_history_file().unwrap();
    assert_eq!(name, "剪贴板历史.md");
    assert!(f.markdown().contains("暂无记录。"));
    let view = f.assistant.shelf_view().unwrap();
    assert!(view.cards.iter().any(|c| c.is_clipboard_history));
}

#[test]
fn clear_removes_the_hidden_record_and_keeps_the_markdown() {
    let mut f = Fixture::new();
    f.copy("一条", NOTES, None);
    assert!(f.record_path().exists());
    f.assistant.clear_clipboard_history().unwrap();
    assert!(!f.record_path().exists());
    assert!(f.history_path().exists(), "清空不删展示文件");
    f.restart();
    assert!(
        f.assistant.clipboard_entries().is_empty(),
        "clear 后重开为空"
    );
}

#[test]
fn removing_the_history_card_also_clears_the_record() {
    let mut f = Fixture::new();
    f.copy("一条", NOTES, None);
    // 内存回收站：文件应被移走。
    f.assistant.remove_file("剪贴板历史.md").unwrap();
    assert!(f.assistant.clipboard_entries().is_empty());
    assert!(!f.record_path().exists());
    f.restart();
    assert!(f.assistant.clipboard_entries().is_empty());
    // 之后再复制，历史文件重新出现且不含旧内容。
    f.copy("新的一条", NOTES, None);
    assert!(f.markdown().contains("新的一条"));
    assert!(!f.markdown().contains("一条\n---"));
}

#[test]
fn removing_other_files_keeps_the_record() {
    let mut f = Fixture::new();
    f.copy("一条", NOTES, None);
    fs::write(f.root.files_dir().join("other.txt"), "x").unwrap();
    f.assistant.remove_file("other.txt").unwrap();
    assert_eq!(f.assistant.clipboard_entries().len(), 1);
}

#[test]
fn ignored_snapshots_are_not_recorded() {
    let mut f = Fixture::new();
    let base = f.snapshot("x", NOTES, None);
    for types in [
        vec!["public.utf8-plain-text", "org.nspasteboard.ConcealedType"],
        vec!["public.utf8-plain-text", "org.nspasteboard.TransientType"],
        vec![
            "public.utf8-plain-text",
            "org.nspasteboard.AutoGeneratedType",
        ],
        vec!["public.utf8-plain-text", "com.agilebits.onepassword"],
        vec![
            "public.utf8-plain-text",
            "de.petermaurer.TransientPasteboardType",
        ],
        vec!["public.file-url", "public.utf8-plain-text"],
        vec!["NSFilenamesPboardType"],
    ] {
        f.change_count += 1;
        let snapshot = ClipboardSnapshot {
            change_count: f.change_count,
            types: types.iter().map(|t| t.to_string()).collect(),
            text: Some("secret".into()),
            ..base.clone()
        };
        assert!(
            !f.assistant.observe_clipboard(&snapshot).unwrap(),
            "{types:?}"
        );
    }
    // 没有文字（如只复制了图片）。
    f.change_count += 1;
    let image_only = ClipboardSnapshot {
        change_count: f.change_count,
        types: vec!["public.png".into()],
        text: None,
        ..base
    };
    assert!(!f.assistant.observe_clipboard(&image_only).unwrap());
    assert!(f.assistant.clipboard_entries().is_empty());
    assert!(!f.history_path().exists());
}

#[test]
fn blank_and_oversized_text_are_ignored() {
    let mut f = Fixture::new();
    assert!(!f.copy("   \n\t  \n", NOTES, None));
    assert!(!f.copy("", NOTES, None));
    let huge = "字".repeat(1_000_001);
    assert!(!f.copy(&huge, NOTES, None), "超过 100 万字符不记录");
    let limit = "字".repeat(1_000_000);
    assert!(f.copy(&limit, NOTES, None), "正好 100 万字符可以记录");
    assert_eq!(f.assistant.clipboard_entries().len(), 1);
}

#[test]
fn unchanged_change_count_is_not_a_new_copy() {
    let mut f = Fixture::new();
    let snapshot = f.snapshot("一条", NOTES, None);
    assert!(f.assistant.observe_clipboard(&snapshot).unwrap());
    assert!(!f.assistant.observe_clipboard(&snapshot).unwrap());
    assert_eq!(f.assistant.clipboard_entries().len(), 1);
}

#[test]
fn recording_can_be_switched_off_without_recording_content_copied_meanwhile() {
    let mut f = Fixture::new();
    f.assistant.set_records_clipboard(false);
    assert!(!f.copy("关闭期间", NOTES, None));
    f.assistant.set_records_clipboard(true);
    // 重新开启时已在剪贴板里的内容不记录，之后的复制才记录。
    let unchanged = f.snapshot("关闭期间", NOTES, None);
    f.change_count -= 1;
    let same_count = ClipboardSnapshot {
        change_count: f.change_count,
        ..unchanged
    };
    assert!(!f.assistant.observe_clipboard(&same_count).unwrap());
    assert!(f.copy("开启之后", NOTES, None));
    assert_eq!(f.assistant.clipboard_entries().len(), 1);
}

#[test]
fn retention_days_default_and_clamp() {
    let mut f = Fixture::new();
    assert_eq!(f.assistant.clipboard_retention_days(), 3);
    assert!(f.assistant.records_clipboard());
    f.assistant.set_clipboard_retention_days(99);
    assert_eq!(f.assistant.clipboard_retention_days(), 30);
    f.assistant.set_clipboard_retention_days(0);
    assert_eq!(f.assistant.clipboard_retention_days(), 1);
}

#[test]
fn reads_and_rewrites_the_swift_record_format() {
    let f = Fixture::new();
    // Swift 版写出的记录：ISO 8601 UTC 无小数秒，language 为空（nil）时省略键。
    let sample = r#"[{"date":"2026-11-15T10:15:00Z","text":"let a = 1;","language":"swift"},{"date":"2026-11-14T09:00:00Z","text":"普通文字"},{"date":"2026-11-14T08:00:00Z","text":"ls -la","language":""}]"#;
    fs::write(f.record_path(), sample).unwrap();
    let mut f = f;
    f.restart();
    let entries = f.assistant.clipboard_entries();
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0].language.as_deref(), Some("swift"));
    assert_eq!(entries[1].language, None);
    assert_eq!(entries[2].language.as_deref(), Some(""));

    // 触发一次写出（时钟在样本最新时间之后）。
    f.clock
        .set(FakeClock::default().now() + Duration::from_secs(2 * 86_400));
    f.copy("新的", NOTES, None);
    let written: serde_json::Value =
        serde_json::from_slice(&fs::read(f.record_path()).unwrap()).unwrap();
    let items = written.as_array().unwrap();
    assert_eq!(items.len(), 4);
    assert_eq!(items[0]["date"], "2026-11-16T10:15:00Z");
    assert!(
        items[0].get("language").is_none(),
        "language 为空时省略该键"
    );
    assert_eq!(items[1]["date"], "2026-11-15T10:15:00Z");
    assert_eq!(items[1]["language"], "swift");
    assert_eq!(items[2]["text"], "普通文字");
    assert!(items[2].get("language").is_none());
    assert_eq!(items[3]["language"], "", "空语言标签保留为空串");
    assert_eq!(items[3]["date"], "2026-11-14T08:00:00Z");
}

#[test]
fn corrupted_record_is_treated_as_empty() {
    let f = Fixture::new();
    fs::write(f.record_path(), "不是 JSON").unwrap();
    let mut f = f;
    f.restart();
    assert!(f.assistant.clipboard_entries().is_empty());
    assert!(f.copy("仍可记录", NOTES, None));
}

#[test]
fn startup_and_new_copies_enforce_both_limits() {
    let mut f = Fixture::new();
    // 旧版数据，含一条过期记录和 105 条同秒记录（新到旧）。
    let mut rows = vec![serde_json::json!({"date":"2026-11-01T00:00:00Z","text":"已过期"})];
    rows.extend((1..=105).rev().map(|i| {
        serde_json::json!({
            "date":"2026-11-14T10:15:00Z","text":format!("记录{i:03}")
        })
    }));
    fs::write(f.record_path(), serde_json::to_vec(&rows).unwrap()).unwrap();
    f.restart();
    assert!(f.assistant.prune_clipboard_history().unwrap());
    assert_eq!(f.assistant.clipboard_entries().len(), 100);
    assert_eq!(f.assistant.clipboard_entries()[99].text, "记录006");
    assert!(!f.markdown().contains("已过期"));
    f.copy("记录106", NOTES, None);
    let md = f.markdown();
    assert_eq!(md.matches("\n### ").count(), 100);
    assert!(md.find("记录106").unwrap() < md.find("记录105").unwrap());
    assert!(!md.contains("记录006"));
    f.restart();
    assert_eq!(f.assistant.clipboard_entries().len(), 100);
    assert_eq!(f.assistant.clipboard_entries()[99].text, "记录007");
    f.advance(4 * 86_400);
    f.copy("保留期内", NOTES, None);
    assert_eq!(f.assistant.clipboard_entries().len(), 1);
    assert!(!f.markdown().contains("记录106"));
}
