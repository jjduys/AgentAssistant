//! 托管文件存储（Store）：原版 `--self-test` 中 FileStore 与 3 天保留的断言，
//! 以及访问记录与 Swift 版 `.access-history.json` 的格式互通、文本读取规则。
//! 每个测试独占临时目录；时间由测试显式传入。

use std::fs;
use std::time::{Duration, SystemTime};

use agentassistant_core::store::{
    apple_seconds, decode_text, system_time_from_apple, Store, SHELF_RETENTION,
};
use agentassistant_core::testing::TempDir;

/// 以 Apple 参考日期秒数构造时间（与访问记录文件里的数值同一尺度）。
fn at(apple: f64) -> SystemTime {
    system_time_from_apple(apple)
}

fn names(store: &Store) -> Vec<String> {
    store.files().unwrap().into_iter().map(|f| f.name).collect()
}

#[test]
fn duplicate_names_get_numeric_suffixes_before_the_extension() {
    let tmp = TempDir::new("store-unique");
    let mut store = Store::open_at(tmp.path()).unwrap();

    let a = store.create("a.txt", b"one", at(100.0)).unwrap();
    let b = store.create("a.txt", b"two", at(101.0)).unwrap();
    let c = store.create("a.txt", b"three", at(102.0)).unwrap();
    let plain = store.create("noext", b"", at(103.0)).unwrap();
    let plain2 = store.create("noext", b"", at(104.0)).unwrap();

    assert_eq!(
        (a.as_str(), b.as_str(), c.as_str()),
        ("a.txt", "a 2.txt", "a 3.txt")
    );
    assert_eq!((plain.as_str(), plain2.as_str()), ("noext", "noext 2"));
    assert_eq!(store.read_text("a.txt").unwrap(), "one");
    assert_eq!(store.read_text("a 2.txt").unwrap(), "two");
}

#[test]
fn create_strips_directory_components_from_the_name() {
    let tmp = TempDir::new("store-clean");
    let mut store = Store::open_at(tmp.path()).unwrap();

    let name = store.create("../escape/x.md", b"x", at(1.0)).unwrap();

    assert_eq!(name, "x.md");
    assert!(tmp.path().join("x.md").is_file());
}

#[test]
fn save_text_writes_utf8_and_leaves_no_temporary_files() {
    let tmp = TempDir::new("store-save");
    let mut store = Store::open_at(tmp.path()).unwrap();
    let a = store.create("a.txt", b"one", at(1.0)).unwrap();

    store.save_text(&a, "updated 中文", at(2.0)).unwrap();

    assert_eq!(
        fs::read(tmp.path().join("a.txt")).unwrap(),
        "updated 中文".as_bytes()
    );
    assert_eq!(store.read_text("a.txt").unwrap(), "updated 中文");
    let leftovers: Vec<_> = fs::read_dir(tmp.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains(".tmp-"))
        .collect();
    assert!(leftovers.is_empty(), "不应遗留临时文件：{leftovers:?}");
}

#[test]
fn files_sort_old_to_new_by_access_time_then_by_name() {
    let tmp = TempDir::new("store-sort");
    let mut store = Store::open_at(tmp.path()).unwrap();
    store.create("b.txt", b"b", at(10.0)).unwrap();
    store.create("a.txt", b"a", at(10.0)).unwrap();
    store.create("c.txt", b"c", at(5.0)).unwrap();
    store.create("d.txt", b"d", at(20.0)).unwrap();

    assert_eq!(names(&store), ["c.txt", "a.txt", "b.txt", "d.txt"]);
    store.record_access("c.txt", at(30.0)).unwrap();
    assert_eq!(names(&store), ["a.txt", "b.txt", "d.txt", "c.txt"]);
}

#[test]
fn import_copies_the_original_and_makes_the_copy_latest() {
    let tmp = TempDir::new("store-import");
    let outside = TempDir::new("store-import-src");
    let source = outside.path().join("note.md");
    fs::write(&source, "# 原文").unwrap();
    let mut store = Store::open_at(&tmp.path().join("Files")).unwrap();
    let existing = store.create("note.md", b"existing", at(100.0)).unwrap();

    let copy = store.import_file(&source, at(500.0)).unwrap();

    assert_eq!(copy, "note 2.md");
    assert!(source.is_file(), "原文件应保留");
    assert_eq!(fs::read_to_string(&source).unwrap(), "# 原文");
    assert_eq!(store.read_text(&copy).unwrap(), "# 原文");
    assert_eq!(store.read_text(&existing).unwrap(), "existing");
    assert_eq!(store.latest_file().unwrap().unwrap().name, "note 2.md");
    let modified = fs::metadata(store.path_of(&copy))
        .unwrap()
        .modified()
        .unwrap();
    assert_eq!(modified, at(500.0), "副本修改时间应设为导入时间");
}

#[test]
fn import_rejects_unsupported_files_and_directories_with_the_original_message() {
    let tmp = TempDir::new("store-import-bad");
    let outside = TempDir::new("store-import-bad-src");
    fs::write(outside.path().join("tool.exe"), "x").unwrap();
    fs::create_dir_all(outside.path().join("dir.md")).unwrap();
    let mut store = Store::open_at(tmp.path()).unwrap();

    let exe = store
        .import_file(&outside.path().join("tool.exe"), at(1.0))
        .unwrap_err();
    let dir = store
        .import_file(&outside.path().join("dir.md"), at(1.0))
        .unwrap_err();

    assert_eq!(exe.to_string(), "不支持这个文件：tool.exe");
    assert_eq!(dir.to_string(), "不支持这个文件：dir.md");
    assert!(names(&store).is_empty());
}

#[test]
fn access_order_survives_reopening_and_reads_do_not_change_it() {
    let tmp = TempDir::new("store-reopen");
    let mut store = Store::open_at(tmp.path()).unwrap();
    store.create("a.txt", b"a", at(100.0)).unwrap();
    store.create("b.txt", b"b", at(50.0)).unwrap();
    store.record_access("b.txt", at(200.0)).unwrap();

    let reopened = Store::open_at(tmp.path()).unwrap();
    assert_eq!(reopened.latest_file().unwrap().unwrap().name, "b.txt");
    let _ = reopened.read_text("a.txt").unwrap();
    let _ = reopened.files().unwrap();
    assert_eq!(reopened.latest_file().unwrap().unwrap().name, "b.txt");
}

#[test]
fn deleting_a_file_removes_it_from_latest_and_an_empty_store_has_no_latest() {
    let tmp = TempDir::new("store-delete");
    let mut store = Store::open_at(tmp.path()).unwrap();
    assert!(store.latest_file().unwrap().is_none());
    let a = store.create("a.txt", b"a", at(100.0)).unwrap();
    let b = store.create("b.txt", b"b", at(200.0)).unwrap();
    assert_eq!(store.latest_file().unwrap().unwrap().name, b);

    fs::remove_file(tmp.path().join(&b)).unwrap();

    assert_eq!(store.latest_file().unwrap().unwrap().name, a);
}

#[test]
fn pasted_text_is_saved_verbatim_as_a_markdown_note_and_becomes_latest() {
    let tmp = TempDir::new("store-paste");
    let mut store = Store::open_at(tmp.path()).unwrap();
    let text = "# 中文\n\n**内容**🙂";

    let name = store
        .create_pasted_text(text, "20261115-101500", at(300.0))
        .unwrap();

    assert_eq!(name, "便签-20261115-101500.md");
    assert_eq!(store.read_text(&name).unwrap(), text);
    assert_eq!(store.latest_file().unwrap().unwrap().name, name);
}

#[test]
fn created_imported_and_edited_files_each_become_latest_and_empty_images_are_images() {
    let tmp = TempDir::new("store-latest");
    let outside = TempDir::new("store-latest-src");
    fs::write(outside.path().join("src.txt"), "s").unwrap();
    let mut store = Store::open_at(tmp.path()).unwrap();
    let pasted = store.create_pasted_text("p", "t", at(100.0)).unwrap();

    let imported = store
        .import_file(&outside.path().join("src.txt"), at(200.0))
        .unwrap();
    assert_eq!(store.latest_file().unwrap().unwrap().name, imported);
    let image = store.create("picture.png", b"", at(300.0)).unwrap();
    let latest = store.latest_file().unwrap().unwrap();
    assert!(latest.is_image() && latest.name == image);
    store.save_text(&pasted, "edited", at(400.0)).unwrap();
    assert_eq!(store.latest_file().unwrap().unwrap().name, pasted);
}

#[test]
fn only_visible_regular_files_with_supported_extensions_are_listed() {
    let tmp = TempDir::new("store-filter");
    fs::write(tmp.path().join("a.MD"), "x").unwrap();
    fs::write(tmp.path().join("b.exe"), "x").unwrap();
    fs::write(tmp.path().join("c"), "x").unwrap();
    fs::write(tmp.path().join(".hidden.md"), "x").unwrap();
    fs::create_dir_all(tmp.path().join("folder.md")).unwrap();
    for ext in [
        "markdown", "json", "xml", "txt", "csv", "png", "jpg", "jpeg", "gif", "heic", "heif",
        "tif", "tiff", "webp", "bmp",
    ] {
        fs::write(tmp.path().join(format!("f.{ext}")), "x").unwrap();
    }
    let store = Store::open_at(tmp.path()).unwrap();

    let listed = names(&store);

    assert_eq!(listed.len(), 16, "{listed:?}");
    assert!(listed.contains(&"a.MD".to_string()));
    assert!(!listed
        .iter()
        .any(|n| n == "b.exe" || n == "c" || n == ".hidden.md" || n == "folder.md"));
}

#[test]
fn files_without_access_records_fall_back_to_file_times() {
    let tmp = TempDir::new("store-fallback");
    fs::write(tmp.path().join("new.txt"), "x").unwrap();
    let store = Store::open_at(tmp.path()).unwrap();

    let file = store.latest_file().unwrap().unwrap();

    let age = SystemTime::now()
        .duration_since(file.last_accessed)
        .unwrap_or_default();
    assert!(
        age < Duration::from_secs(60),
        "回退时间应为文件的创建/修改时间"
    );
}

#[test]
fn recent_files_keep_only_the_last_three_days_including_the_boundary() {
    let tmp = TempDir::new("store-retention");
    let mut store = Store::open_at(tmp.path()).unwrap();
    let now = at(1_000_000.0);
    store.create("fresh.md", b"new", now).unwrap();
    store.create("edge.md", b"edge", now).unwrap();
    store.create("stale.md", b"old", now).unwrap();
    store.create("exact.md", b"exact", now).unwrap();
    store
        .record_access("edge.md", now - SHELF_RETENTION + Duration::from_secs(60))
        .unwrap();
    store
        .record_access("stale.md", now - SHELF_RETENTION - Duration::from_secs(60))
        .unwrap();
    store
        .record_access("exact.md", now - SHELF_RETENTION)
        .unwrap();

    let recent: Vec<_> = store
        .recent_files(now, SHELF_RETENTION)
        .unwrap()
        .into_iter()
        .map(|f| f.name)
        .collect();

    assert_eq!(
        recent,
        ["exact.md", "edge.md", "fresh.md"],
        "含 3 天边界，旧→新"
    );
    assert!(
        tmp.path().join("stale.md").exists() && names(&store).len() == 4,
        "过期文件仍在磁盘"
    );
}

// —— 与 Swift 版 .access-history.json 的格式互通 ——

#[test]
fn swift_access_history_is_read_and_rewritten_with_the_same_numeric_values() {
    let tmp = TempDir::new("store-compat");
    fs::write(tmp.path().join("a.txt"), "a").unwrap();
    fs::write(tmp.path().join("b.md"), "b").unwrap();
    // Swift JSONEncoder 默认日期策略：Apple 参考日期起的秒数（浮点）。
    fs::write(
        tmp.path().join(".access-history.json"),
        r#"{"便签-20261115-101500.md":782000000.123,"a.txt":782000100.0,"b.md":782000200.5}"#,
    )
    .unwrap();

    let mut store = Store::open_at(tmp.path()).unwrap();
    let files = store.files().unwrap();
    assert_eq!(
        files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
        ["a.txt", "b.md"]
    );
    assert!((apple_seconds(files[0].last_accessed) - 782_000_100.0).abs() < 1e-3);
    assert!((apple_seconds(files[1].last_accessed) - 782_000_200.5).abs() < 1e-3);

    store.record_access("a.txt", at(782_000_300.25)).unwrap();

    let written: serde_json::Value =
        serde_json::from_slice(&fs::read(tmp.path().join(".access-history.json")).unwrap())
            .unwrap();
    let object = written.as_object().unwrap();
    assert_eq!(object.len(), 3, "未托管文件的记录也应原样保留");
    assert_eq!(
        object["便签-20261115-101500.md"].as_f64().unwrap(),
        782_000_000.123
    );
    assert_eq!(object["b.md"].as_f64().unwrap(), 782_000_200.5);
    assert!((object["a.txt"].as_f64().unwrap() - 782_000_300.25).abs() < 1e-3);
}

#[test]
fn written_access_history_is_a_flat_object_of_apple_reference_seconds() {
    let tmp = TempDir::new("store-format");
    let mut store = Store::open_at(tmp.path()).unwrap();
    // 2001-01-01T00:00:10Z 之后 1 小时。
    store.create("a.txt", b"a", at(3600.0)).unwrap();

    let text = fs::read_to_string(tmp.path().join(".access-history.json")).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&text).unwrap();

    assert_eq!(parsed["a.txt"].as_f64().unwrap(), 3600.0);
    assert_eq!(parsed.as_object().unwrap().len(), 1);
}

#[test]
fn corrupt_access_history_makes_opening_fail() {
    let tmp = TempDir::new("store-corrupt");
    fs::write(tmp.path().join(".access-history.json"), "not json").unwrap();

    let err = Store::open_at(tmp.path()).unwrap_err().to_string();

    assert!(err.contains("访问记录"), "{err}");
}

// —— 文本读取规则 ——

#[test]
fn read_text_handles_utf8_bom_and_bom_prefixed_utf16() {
    let tmp = TempDir::new("store-text");
    let store = Store::open_at(tmp.path()).unwrap();
    let write = |name: &str, bytes: &[u8]| fs::write(tmp.path().join(name), bytes).unwrap();
    write("plain.txt", "你好 abc".as_bytes());
    write(
        "bom.txt",
        &[&[0xEF, 0xBB, 0xBF][..], "带BOM".as_bytes()].concat(),
    );
    let units: Vec<u16> = "宽字符🙂".encode_utf16().collect();
    write(
        "le.txt",
        &[
            &[0xFF, 0xFE][..],
            &units
                .iter()
                .flat_map(|u| u.to_le_bytes())
                .collect::<Vec<_>>(),
        ]
        .concat(),
    );
    write(
        "be.txt",
        &[
            &[0xFE, 0xFF][..],
            &units
                .iter()
                .flat_map(|u| u.to_be_bytes())
                .collect::<Vec<_>>(),
        ]
        .concat(),
    );
    write("empty.txt", b"");

    assert_eq!(store.read_text("plain.txt").unwrap(), "你好 abc");
    assert_eq!(store.read_text("bom.txt").unwrap(), "带BOM");
    assert_eq!(store.read_text("le.txt").unwrap(), "宽字符🙂");
    assert_eq!(store.read_text("be.txt").unwrap(), "宽字符🙂");
    assert_eq!(store.read_text("empty.txt").unwrap(), "");
}

#[test]
fn read_text_rejects_other_encodings_with_the_original_message() {
    let tmp = TempDir::new("store-text-bad");
    let store = Store::open_at(tmp.path()).unwrap();
    // GBK 编码的“你好”与无 BOM 的 UTF-16 都不是合法输入。
    fs::write(tmp.path().join("gbk.txt"), [0xC4, 0xE3, 0xBA, 0xC3]).unwrap();
    fs::write(tmp.path().join("nobom16.txt"), [0x41, 0x00, 0xFF, 0xFF]).unwrap();

    for name in ["gbk.txt", "nobom16.txt"] {
        assert_eq!(
            store.read_text(name).unwrap_err().to_string(),
            "文件不是 UTF-8 或带 BOM 的 UTF-16 文本。请转换编码后导入。",
            "{name}"
        );
    }
    assert!(
        decode_text(&[0xFF, 0xFE, 0x00]).is_err(),
        "奇数字节的 UTF-16 无效"
    );
}

#[test]
fn reading_a_missing_file_reports_which_file() {
    let tmp = TempDir::new("store-missing");
    let store = Store::open_at(tmp.path()).unwrap();

    let err = store.read_text("nope.md").unwrap_err().to_string();

    assert!(err.contains("nope.md"), "{err}");
}

#[cfg(unix)]
mod import_robustness {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// 让访问记录文件变成目录，使 `record_access` 必然失败。
    fn break_history(dir: &std::path::Path) {
        fs::create_dir(dir.join(".access-history.json")).unwrap();
    }

    #[test]
    fn read_only_source_can_be_imported_with_modified_time_set() {
        let tmp = TempDir::new("store-import-ro");
        let src = tmp.path().join("ro.txt");
        fs::write(&src, "x").unwrap();
        fs::set_permissions(&src, fs::Permissions::from_mode(0o444)).unwrap();
        let mut store = Store::open_at(&tmp.path().join("files")).unwrap();

        let name = store.import_file(&src, at(5000.0)).unwrap();

        assert_eq!(name, "ro.txt");
        let files = store.files().unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].modified, at(5000.0));
    }

    #[test]
    fn failed_import_leaves_no_copy_behind() {
        let tmp = TempDir::new("store-import-fail");
        let src = tmp.path().join("a.txt");
        fs::write(&src, "x").unwrap();
        let dir = tmp.path().join("files");
        let mut store = Store::open_at(&dir).unwrap();
        break_history(&dir);

        assert!(store.import_file(&src, at(1.0)).is_err());
        assert!(!dir.join("a.txt").exists(), "失败后不得留下副本");
        // 再试一次仍得到原名，而不是 `a 2.txt`
        assert!(store.import_file(&src, at(2.0)).is_err());
        assert!(!dir.join("a 2.txt").exists());
    }

    #[test]
    fn failed_create_leaves_no_file_behind() {
        let tmp = TempDir::new("store-create-fail");
        let dir = tmp.path().join("files");
        let mut store = Store::open_at(&dir).unwrap();
        break_history(&dir);

        assert!(store.create("n.md", b"hi", at(1.0)).is_err());
        assert!(!dir.join("n.md").exists());
    }
}
