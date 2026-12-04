//! 核心门面 `Assistant`：以给定数据根打开，吊栏卡片列出存储目录里的托管文件（任务单 01 示踪弹，02 起改为卡片视图）。

use std::fs;

use agentassistant_core::testing::{fake_ports, TempDir};
use agentassistant_core::{Assistant, DataRoot};

/// 吊栏卡片上的文件名（按卡片顺序）。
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
fn opening_creates_the_storage_directory() {
    let tmp = TempDir::new("open-creates");
    let root = DataRoot::new(tmp.path().join("nested/root"));

    let _assistant = Assistant::open(root.clone(), fake_ports()).unwrap();

    assert!(root.files_dir().is_dir());
}

#[test]
fn empty_storage_directory_lists_no_files() {
    let tmp = TempDir::new("open-empty");
    let assistant = Assistant::open(DataRoot::new(tmp.path().to_path_buf()), fake_ports()).unwrap();

    assert_eq!(card_names(&assistant), Vec::<String>::new());
}

#[test]
fn lists_visible_regular_files_skipping_hidden_files_and_directories() {
    let tmp = TempDir::new("open-list");
    let root = DataRoot::new(tmp.path().to_path_buf());
    let files = root.files_dir();
    fs::create_dir_all(files.join("子目录")).unwrap();
    fs::write(files.join("b.txt"), "b").unwrap();
    fs::write(files.join("a.md"), "# a").unwrap();
    fs::write(files.join(".access-history.json"), "{}").unwrap();

    let assistant = Assistant::open(root, fake_ports()).unwrap();

    // 无访问记录时按文件时间排序，同刻创建的文件顺序不定，这里只断言集合。
    let mut names = card_names(&assistant);
    names.sort();
    assert_eq!(names, vec!["a.md", "b.txt"]);
}

#[test]
fn file_list_reflects_changes_made_after_opening() {
    let tmp = TempDir::new("open-live");
    let root = DataRoot::new(tmp.path().to_path_buf());
    let assistant = Assistant::open(root.clone(), fake_ports()).unwrap();

    fs::write(root.files_dir().join("便签.md"), "x").unwrap();

    assert_eq!(card_names(&assistant), vec!["便签.md"]);
}

#[test]
fn opening_fails_when_storage_directory_cannot_be_created() {
    let tmp = TempDir::new("open-fail");
    let blocker = tmp.path().join("not-a-dir");
    fs::write(&blocker, "file").unwrap();

    let result = Assistant::open(DataRoot::new(blocker), fake_ports());

    let message = result.err().expect("应打开失败").to_string();
    assert!(
        message.contains("存储目录"),
        "错误文案应说明存储目录：{message}"
    );
}
