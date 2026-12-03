//! 门面·打开、保存、移出、最近文件：打开返回文本或图片目标、保存后成为最新、
//! 移出经回收站接口且不改访问记录、最近文件回退。

use std::fs;
use std::sync::Arc;
use std::time::Duration;

use agentassistant_core::assistant::OpenTarget;
use agentassistant_core::ports::Ports;
use agentassistant_core::testing::{fake_ports, FakeClock, MemoryTrash, TempDir};
use agentassistant_core::{Assistant, DataRoot};

struct Fixture {
    _tmp: TempDir,
    root: DataRoot,
    clock: Arc<FakeClock>,
    trash: Arc<MemoryTrash>,
}

impl Fixture {
    fn new() -> Self {
        let tmp = TempDir::new("documents");
        let root = DataRoot::new(tmp.path().to_path_buf());
        fs::create_dir_all(root.files_dir()).unwrap();
        Self {
            _tmp: tmp,
            root,
            // 文件落盘时间是真实时间，时钟从“现在”起步，才能保证后续访问晚于文件修改时间
            clock: Arc::new(FakeClock::at(
                std::time::SystemTime::now() + Duration::from_secs(5),
            )),
            trash: Arc::new(MemoryTrash::default()),
        }
    }

    fn write(&self, name: &str, bytes: impl AsRef<[u8]>) {
        fs::write(self.root.files_dir().join(name), bytes).unwrap();
    }

    fn open(&self) -> Assistant {
        let ports = Ports {
            clock: self.clock.clone(),
            trash: self.trash.clone(),
            ..fake_ports()
        };
        Assistant::open(self.root.clone(), ports).unwrap()
    }
}

fn shelf_names(a: &Assistant) -> Vec<String> {
    a.shelf_view()
        .unwrap()
        .cards
        .into_iter()
        .map(|c| c.name)
        .collect()
}

#[test]
fn 打开文本返回全文并成为最新() {
    let f = Fixture::new();
    f.write("a.txt", "甲");
    f.write("b.md", "乙");
    let mut a = f.open();
    f.clock.advance(Duration::from_secs(10));
    let target = a.open_file("a.txt").unwrap();
    assert_eq!(
        target,
        OpenTarget::Text {
            name: "a.txt".into(),
            path: f.root.files_dir().join("a.txt"),
            text: "甲".into()
        }
    );
    assert_eq!(shelf_names(&a).last().unwrap(), "a.txt");
}

#[test]
fn 打开图片返回路径并记录访问() {
    let f = Fixture::new();
    f.write("x.txt", "x");
    f.write("p.PNG", [0x89, b'P', b'N', b'G']);
    let mut a = f.open();
    f.clock.advance(Duration::from_secs(10));
    let target = a.open_file("p.PNG").unwrap();
    assert!(matches!(target, OpenTarget::Image { ref name, .. } if name == "p.PNG"));
    assert_eq!(shelf_names(&a).last().unwrap(), "p.PNG");
}

#[test]
fn 编码不支持时报错且不记录访问() {
    let f = Fixture::new();
    f.write("old.txt", "旧");
    f.write("gbk.txt", [0xC4, 0xE3, 0xBA, 0xC3]);
    let mut a = f.open();
    f.clock.advance(Duration::from_secs(10));
    a.open_file("old.txt").unwrap();
    f.clock.advance(Duration::from_secs(10));
    let err = a.open_file("gbk.txt").unwrap_err();
    assert_eq!(
        err.to_string(),
        "文件不是 UTF-8 或带 BOM 的 UTF-16 文本。请转换编码后导入。"
    );
    assert_eq!(shelf_names(&a).last().unwrap(), "old.txt");
}

#[test]
fn 保存后原子落盘并成为最新() {
    let f = Fixture::new();
    f.write("a.txt", "旧");
    f.write("b.txt", "乙");
    let mut a = f.open();
    f.clock.advance(Duration::from_secs(10));
    a.save_text("a.txt", "新内容\n第二行").unwrap();
    assert_eq!(
        fs::read(f.root.files_dir().join("a.txt")).unwrap(),
        "新内容\n第二行".as_bytes()
    );
    assert_eq!(shelf_names(&a).last().unwrap(), "a.txt");
    // 没有遗留临时文件
    let leftovers: Vec<_> = fs::read_dir(f.root.files_dir())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains(".tmp-"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

#[test]
fn 重新读取不改访问记录() {
    let f = Fixture::new();
    f.write("a.txt", "一");
    f.write("b.txt", "二");
    let mut a = f.open();
    a.open_file("b.txt").unwrap();
    f.clock.advance(Duration::from_secs(10));
    f.write("a.txt", "外部改了");
    assert_eq!(a.reload_text("a.txt").unwrap(), "外部改了");
    assert_eq!(shelf_names(&a).last().unwrap(), "b.txt");
}

#[test]
fn 移出经回收站且不改访问记录() {
    let f = Fixture::new();
    f.write("a.txt", "一");
    f.write("b.txt", "二");
    let mut a = f.open();
    a.open_file("a.txt").unwrap();
    f.clock.advance(Duration::from_secs(10));
    a.open_file("b.txt").unwrap();
    let history = f.root.files_dir().join(".access-history.json");
    let before = fs::read(&history).unwrap();

    a.remove_file("b.txt").unwrap();

    assert_eq!(f.trash.moved(), vec![f.root.files_dir().join("b.txt")]);
    assert_eq!(fs::read(&history).unwrap(), before, "移出不应改访问记录");
    assert_eq!(shelf_names(&a), vec!["a.txt".to_string()]);
}

#[test]
fn 移出缺失文件时报错() {
    let f = Fixture::new();
    let mut a = f.open();
    assert!(a.remove_file("不存在.txt").is_err());
    assert!(f.trash.moved().is_empty());
}

#[test]
fn 最近文件回退与空目录() {
    let f = Fixture::new();
    let mut a = f.open();
    assert_eq!(a.open_latest_file().unwrap(), None, "空目录返回 None");

    f.write("a.txt", "一");
    f.write("b.txt", "二");
    a.open_file("a.txt").unwrap();
    f.clock.advance(Duration::from_secs(10));
    a.open_file("b.txt").unwrap();
    assert_eq!(a.open_latest_file().unwrap().unwrap().name(), "b.txt");

    // 最新的被移出后回退到上一个
    a.remove_file("b.txt").unwrap();
    assert_eq!(a.open_latest_file().unwrap().unwrap().name(), "a.txt");
}

#[test]
fn 最近文件不受三天窗口限制() {
    let f = Fixture::new();
    f.write("old.txt", "旧");
    let mut a = f.open();
    a.open_file("old.txt").unwrap();
    f.clock.advance(Duration::from_secs(10 * 24 * 3600));
    assert!(shelf_names(&a).is_empty());
    assert_eq!(a.open_latest_file().unwrap().unwrap().name(), "old.txt");
}

#[test]
fn 拒绝带目录部分或隐藏的文件名() {
    let f = Fixture::new();
    let mut a = f.open();
    assert!(a.open_file("../x.txt").is_err());
    assert!(a.open_file(".access-history.json").is_err());
    assert!(a.save_text("a/b.txt", "x").is_err());
    assert!(a.remove_file("../x.txt").is_err());
}

#[test]
fn 访问记录让文件成为最新() {
    let f = Fixture::new();
    f.write("a.txt", "一");
    f.write("b.txt", "二");
    let mut a = f.open();
    f.clock.advance(Duration::from_secs(10));
    a.touch_file("a.txt").unwrap();
    assert_eq!(shelf_names(&a).last().unwrap(), "a.txt");
}

#[test]
fn 打开但不记访问返回内容且不改变顺序与访问时间() {
    let f = Fixture::new();
    f.write("a.md", "# a");
    f.write("b.md", "# b");
    let mut a = f.open();
    a.touch_file("a.md").unwrap();
    f.clock.advance(Duration::from_secs(1));
    a.touch_file("b.md").unwrap();
    let before = fs::read_to_string(f.root.files_dir().join(".access-history.json")).unwrap();
    f.clock.advance(Duration::from_secs(1));

    let target = a.open_file_without_access("a.md").unwrap();

    assert_eq!(target.name(), "a.md");
    assert!(matches!(target, OpenTarget::Text { ref text, .. } if text == "# a"));
    assert_eq!(shelf_names(&a), vec!["a.md", "b.md"], "顺序不变");
    let after = fs::read_to_string(f.root.files_dir().join(".access-history.json")).unwrap();
    assert_eq!(before, after, "访问记录不变");
}

#[test]
fn 打开但不记访问同样校验编码与文件名() {
    let f = Fixture::new();
    f.write("bad.txt", [0x80u8, 0x81, 0x82]);
    f.write("p.png", [1u8]);
    let mut a = f.open();

    assert!(a.open_file_without_access("bad.txt").is_err());
    assert!(a.open_file_without_access("../x").is_err());
    assert!(matches!(
        a.open_file_without_access("p.png").unwrap(),
        OpenTarget::Image { .. }
    ));
}
