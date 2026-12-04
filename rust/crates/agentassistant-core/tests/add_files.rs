//! 门面·添加文件（任务单 03）：粘贴分支优先级、文件名规则、新建命名与初始内容、导入错误文案、
//! 重名避让、添加后成为最新。系统时间用可控时钟，外部文件放在隔离临时目录。

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use agentassistant_core::assistant::PasteContent;
use agentassistant_core::documents::{
    new_document_dialog_title, new_document_menu_title, NEW_DOCUMENT_EXTENSIONS,
};
use agentassistant_core::testing::{fake_ports, FakeClock, TempDir};
use agentassistant_core::{Assistant, DataRoot};

struct Fixture {
    _tmp: TempDir,
    root: DataRoot,
    external: PathBuf,
    clock: Arc<FakeClock>,
    assistant: Assistant,
}

impl Fixture {
    fn new(label: &str) -> Self {
        let tmp = TempDir::new(label);
        let root = DataRoot::new(tmp.path().join("root"));
        let external = tmp.path().join("external");
        fs::create_dir_all(&external).unwrap();
        let clock = Arc::new(FakeClock::default());
        let mut ports = fake_ports();
        ports.clock = clock.clone();
        let assistant = Assistant::open(root.clone(), ports).unwrap();
        Self {
            _tmp: tmp,
            root,
            external,
            clock,
            assistant,
        }
    }

    fn external_file(&self, name: &str, contents: &[u8]) -> PathBuf {
        let path = self.external.join(name);
        fs::write(&path, contents).unwrap();
        path
    }

    fn stored(&self, name: &str) -> Vec<u8> {
        fs::read(self.root.files_dir().join(name)).unwrap()
    }

    /// 吊栏上最新（最右）一张卡片对应的文件名。
    fn newest_card(&self) -> String {
        let view = self.assistant.shelf_view().unwrap();
        view.cards.last().expect("吊栏应有卡片").name.clone()
    }
}

fn text(s: &str) -> PasteContent {
    PasteContent {
        text: Some(s.to_string()),
        ..Default::default()
    }
}

#[test]
fn pasted_text_becomes_a_sticky_note_named_by_local_time() {
    let mut f = Fixture::new("add-text");
    let report = f.assistant.paste(text("# 中文\n\n**内容**🙂"));
    assert_eq!(report.added, vec!["便签-20261114-101500.md"]);
    assert!(report.errors.is_empty());
    assert_eq!(
        f.stored("便签-20261114-101500.md"),
        "# 中文\n\n**内容**🙂".as_bytes()
    );

    // 本地时区偏移（东八区）体现在文件名里，跨日也正确。
    f.clock.set_utc_offset_secs(8 * 3600);
    f.clock.advance(Duration::from_secs(6 * 3600));
    let report = f.assistant.paste(text("晚"));
    assert_eq!(report.added, vec!["便签-20261115-001500.md"]);
}

#[test]
fn pasted_png_and_converted_tiff_become_screenshot_files() {
    let mut f = Fixture::new("add-image");
    let png = b"\x89PNG-data".to_vec();
    let report = f.assistant.paste(PasteContent {
        png: Some(png.clone()),
        ..Default::default()
    });
    assert_eq!(report.added, vec!["截图-20261114-101500.png"]);
    assert_eq!(f.stored("截图-20261114-101500.png"), png);

    f.clock.advance(Duration::from_secs(1));
    let converted = b"\x89PNG-from-tiff".to_vec();
    let report = f.assistant.paste(PasteContent {
        tiff_as_png: Some(converted.clone()),
        ..Default::default()
    });
    assert_eq!(report.added, vec!["截图-20261114-101501.png"]);
    assert_eq!(f.stored("截图-20261114-101501.png"), converted);
}

#[test]
fn paste_branch_priority_is_files_then_png_then_tiff_then_text() {
    let mut f = Fixture::new("add-priority");
    let file = f.external_file("note.txt", b"from file");
    // 文件 URL 压过一切：只导入文件，不生成便签或截图。
    let report = f.assistant.paste(PasteContent {
        file_paths: vec![file],
        png: Some(b"png".to_vec()),
        tiff_as_png: Some(b"tiff".to_vec()),
        text: Some("text".into()),
    });
    assert_eq!(report.added, vec!["note.txt"]);

    // PNG 压过 TIFF 与文字。
    f.clock.advance(Duration::from_secs(1));
    let report = f.assistant.paste(PasteContent {
        png: Some(b"png".to_vec()),
        tiff_as_png: Some(b"tiff".to_vec()),
        text: Some("text".into()),
        ..Default::default()
    });
    assert_eq!(report.added, vec!["截图-20261114-101501.png"]);
    assert_eq!(f.stored("截图-20261114-101501.png"), b"png");

    // TIFF 压过文字。
    f.clock.advance(Duration::from_secs(1));
    let report = f.assistant.paste(PasteContent {
        tiff_as_png: Some(b"tiff".to_vec()),
        text: Some("text".into()),
        ..Default::default()
    });
    assert_eq!(f.stored(&report.added[0]), b"tiff");
    assert_eq!(report.added, vec!["截图-20261114-101502.png"]);
}

#[test]
fn paste_with_nothing_attachable_reports_the_original_message() {
    let mut f = Fixture::new("add-nothing");
    let report = f.assistant.paste(PasteContent::default());
    assert!(report.added.is_empty());
    assert_eq!(
        report.error_message().as_deref(),
        Some("剪贴板中没有可挂载的文件、图片或文字。")
    );
    assert!(f.assistant.shelf_view().unwrap().cards.is_empty());
}

#[test]
fn import_copies_files_keeps_originals_and_merges_errors() {
    let mut f = Fixture::new("add-import");
    let good = f.external_file("a.md", b"# a");
    let bad = f.external_file("tool.exe", b"MZ");
    let second_bad = f.external_file("movie.mov", b"..");
    let dir = f.external.join("folder.txt");
    fs::create_dir_all(&dir).unwrap();

    let report = f
        .assistant
        .import_files(&[good.clone(), bad, second_bad, dir]);
    assert_eq!(report.added, vec!["a.md"]);
    assert_eq!(f.stored("a.md"), b"# a");
    assert!(Path::new(&good).exists(), "原文件应保留");
    assert_eq!(
        report.error_message().as_deref(),
        Some("不支持这个文件：tool.exe\n不支持这个文件：movie.mov\n不支持这个文件：folder.txt")
    );
}

#[test]
fn importing_the_same_name_twice_avoids_collisions() {
    let mut f = Fixture::new("add-dup");
    let file = f.external_file("a.txt", b"one");
    f.assistant.import_files(std::slice::from_ref(&file));
    f.clock.advance(Duration::from_secs(1));
    let report = f.assistant.import_files(&[file]);
    assert_eq!(report.added, vec!["a 2.txt"]);
    assert_eq!(f.stored("a.txt"), b"one");
    assert_eq!(f.stored("a 2.txt"), b"one");

    // 同一秒内连续粘贴同样的文字也不覆盖。
    let first = f.assistant.paste(text("甲"));
    let second = f.assistant.paste(text("乙"));
    assert_eq!(first.added, vec!["便签-20261114-101501.md"]);
    assert_eq!(second.added, vec!["便签-20261114-101501 2.md"]);
    assert_eq!(f.stored("便签-20261114-101501.md"), "甲".as_bytes());
}

#[test]
fn new_documents_use_default_name_and_the_five_initial_contents() {
    let mut f = Fixture::new("add-create");
    let expected: [(&str, &str); 5] = [
        ("md", "# 便签\n\n"),
        ("txt", ""),
        ("json", "{\n  \"note\": \"\"\n}\n"),
        (
            "xml",
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<note>\n  <text></text>\n</note>\n",
        ),
        ("csv", "名称,内容\n便签,\n"),
    ];
    assert_eq!(
        NEW_DOCUMENT_EXTENSIONS.to_vec(),
        expected.iter().map(|(e, _)| *e).collect::<Vec<_>>()
    );
    for (ext, content) in expected {
        let name = f.assistant.create_document("", ext).unwrap();
        assert_eq!(name, format!("未命名.{ext}"));
        assert_eq!(f.stored(&name), content.as_bytes(), "{ext} 初始内容");
        f.clock.advance(Duration::from_secs(1));
    }
}

#[test]
fn new_document_naming_rules() {
    let mut f = Fixture::new("add-naming");
    let name = |f: &mut Fixture, input: &str, ext: &str| f.assistant.create_document(input, ext);
    assert_eq!(name(&mut f, "  周报  ", "md").unwrap(), "周报.md");
    assert_eq!(name(&mut f, "数据.CSV", "csv").unwrap(), "数据.CSV");
    assert_eq!(name(&mut f, "x.json", "txt").unwrap(), "x.json.txt");
    // 重名避让：第二次新建“未命名”不覆盖。
    assert_eq!(name(&mut f, "未命名", "md").unwrap(), "未命名.md");
    assert_eq!(name(&mut f, "未命名", "md").unwrap(), "未命名 2.md");
    assert!(name(&mut f, "x", "exe").is_err());
}

#[test]
fn every_added_file_becomes_the_newest_card() {
    let mut f = Fixture::new("add-newest");
    let file = f.external_file("imported.json", b"{}");
    f.assistant.import_files(&[file]);
    assert_eq!(f.newest_card(), "imported.json");

    f.clock.advance(Duration::from_secs(5));
    let created = f.assistant.create_document("新的", "txt").unwrap();
    assert_eq!(f.newest_card(), created);

    f.clock.advance(Duration::from_secs(5));
    let pasted = f.assistant.paste(text("hi")).added.remove(0);
    assert_eq!(f.newest_card(), pasted);
}

#[test]
fn menu_titles_follow_the_original_wording() {
    assert_eq!(new_document_menu_title("md"), "MD 文档");
    assert_eq!(new_document_dialog_title("json"), "新建 JSON 文档");
}

#[test]
fn document_name_starting_with_dot_is_rejected_before_writing() {
    let mut f = Fixture::new("dotname");
    for input in [".hidden", "  .x", ".md"] {
        let err = f.assistant.create_document(input, "md").unwrap_err();
        assert!(
            err.to_string().contains("不能以“.”开头"),
            "{input} -> {err}"
        );
    }
    assert!(f.assistant.shelf_view().unwrap().cards.is_empty());
    assert!(f.assistant.create_document("a.b", "md").is_ok());
}

#[test]
fn plus_style_default_markdown_note_avoids_existing_names_without_prompt() {
    // “＋”新建笔记不经命名框：空名称 → 默认“未命名”，已有同名文件依次避让为“未命名 2”“未命名 3”。
    let mut f = Fixture::new("add-plus-note");
    let first = f.assistant.create_document("", "md").unwrap();
    f.clock.advance(Duration::from_secs(1));
    let second = f.assistant.create_document("", "md").unwrap();
    f.clock.advance(Duration::from_secs(1));
    let third = f.assistant.create_document("", "md").unwrap();
    assert_eq!(
        (first.as_str(), second.as_str(), third.as_str()),
        ("未命名.md", "未命名 2.md", "未命名 3.md")
    );
    for name in [&first, &second, &third] {
        assert_eq!(f.stored(name), "# 便签\n\n".as_bytes());
    }
    // 最新者成为吊栏最新卡片
    let view = f.assistant.shelf_view().unwrap();
    assert_eq!(
        view.cards.last().map(|c| c.name.as_str()),
        Some("未命名 3.md")
    );
}
