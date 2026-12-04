//! 门面·截图接收（任务单 09，行为清单 §15.2 截图监视器）：会话、去重、超时、剪贴板、账本。
//! 时间用可控时钟；截图文件真实写盘，元数据（创建时间、标记）由内存环境控制。

use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use agentassistant_core::ports::ClipboardSnapshot;
use agentassistant_core::screenshot::SessionRequest;
use agentassistant_core::testing::{fake_ports, FakeClock, MemoryScreenshotEnv, TempDir};
use agentassistant_core::{Assistant, DataRoot};

const PNG_A: &[u8] = b"\x89PNG\r\n\x1a\nAAAA";
const PNG_B: &[u8] = b"\x89PNG\r\n\x1a\nBBBBBB";

struct Fixture {
    _tmp: TempDir,
    root: DataRoot,
    incoming: PathBuf,
    clock: Arc<FakeClock>,
    env: Rc<MemoryScreenshotEnv>,
    assistant: Assistant,
}

impl Fixture {
    fn new() -> Self {
        let tmp = TempDir::new("screenshot");
        let root = DataRoot::new(tmp.path().join("root"));
        let incoming = tmp.path().join("incoming");
        fs::create_dir_all(&incoming).unwrap();
        let clock = Arc::new(FakeClock::default());
        let env = Rc::new(MemoryScreenshotEnv::default());
        env.set_directories(vec![incoming.clone()]);
        let mut ports = fake_ports();
        ports.clock = clock.clone();
        ports.screenshots = env.clone();
        let assistant = Assistant::open(root.clone(), ports).unwrap();
        Self {
            _tmp: tmp,
            root,
            incoming,
            clock,
            env,
            assistant,
        }
    }

    fn open(&self) -> Assistant {
        let mut ports = fake_ports();
        ports.clock = self.clock.clone();
        ports.screenshots = self.env.clone();
        Assistant::open(self.root.clone(), ports).unwrap()
    }

    fn now(&self) -> SystemTime {
        use agentassistant_core::ports::Clock;
        self.clock.now()
    }

    fn write(&self, name: &str, bytes: &[u8]) {
        self.env
            .write_file(&self.incoming.join(name), bytes, self.now(), false);
    }

    /// 以 0.4 秒为步长推进 `secs` 秒并扫描，返回期间导入的文件名。
    fn run(&mut self, secs: f64) -> Vec<String> {
        let mut out = Vec::new();
        let steps = (secs / 0.4).ceil() as u32;
        for _ in 0..steps {
            self.clock.advance(Duration::from_millis(400));
            out.extend(self.assistant.screenshot_scan());
        }
        out
    }

    fn managed(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.root.files_dir())
            .map(|d| {
                d.filter_map(|e| e.ok())
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .filter(|n| !n.starts_with('.'))
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }
}

#[test]
fn idle_does_not_touch_directory_and_history_is_not_imported() {
    let mut f = Fixture::new();
    f.write("截图-history.png", PNG_A);
    f.run(2.0);
    f.write("截图-outside-session.png", PNG_B);
    f.run(2.0);
    assert_eq!(f.env.list_calls(), 0, "空闲时不得访问截图目录");
    assert!(f.managed().is_empty());
    assert_eq!(
        f.assistant.screenshot_status(),
        "等待截图操作；历史图片不会自动导入"
    );
}

#[test]
fn session_validates_directory_access() {
    let mut f = Fixture::new();
    f.env.set_directory_error(&f.incoming, "Permission denied");
    f.assistant
        .begin_screenshot_session(SessionRequest::default());
    assert!(f
        .assistant
        .screenshot_status()
        .starts_with("无法读取截图目录，自动挂载暂停："));
    assert!(!f.assistant.screenshot_session_active());
}

#[test]
fn ordinary_named_image_is_not_a_screenshot() {
    let mut f = Fixture::new();
    f.assistant
        .begin_screenshot_session(SessionRequest::default());
    f.write("ordinary-image.png", PNG_A);
    assert!(f.run(2.0).is_empty());
    assert!(f.managed().is_empty());
}

#[test]
fn system_marked_file_counts_as_screenshot() {
    let mut f = Fixture::new();
    f.assistant
        .begin_screenshot_session(SessionRequest::default());
    f.env
        .write_file(&f.incoming.join("whatever.png"), PNG_A, f.now(), true);
    assert_eq!(f.run(2.0).len(), 1);
}

#[test]
fn session_imports_exactly_one_stable_screenshot() {
    let mut f = Fixture::new();
    f.assistant
        .begin_screenshot_session(SessionRequest::default());
    f.write("截图-current-session.png", PNG_A);
    // 稳定 0.8 秒之前不导入
    assert!(f.run(0.8).is_empty());
    let imported = f.run(1.6);
    assert_eq!(imported, vec!["截图-current-session.png"]);
    assert_eq!(f.managed(), vec!["截图-current-session.png"]);
    assert_eq!(f.assistant.screenshot_status(), "已挂载本次截图");
    // 会话已结束，再来一张不导入
    f.write("截图-another.png", PNG_B);
    assert!(f.run(2.0).is_empty());
}

#[test]
fn deleted_copy_restart_and_rename_do_not_reimport() {
    let mut f = Fixture::new();
    f.assistant
        .begin_screenshot_session(SessionRequest::default());
    f.write("截图-current-session.png", PNG_A);
    assert_eq!(f.run(2.4).len(), 1);
    fs::remove_file(f.root.files_dir().join("截图-current-session.png")).unwrap();

    f.assistant = f.open(); // 重启：账本持久化
    f.assistant
        .begin_screenshot_session(SessionRequest::default());
    f.write("截图-renamed-copy.png", PNG_A);
    assert!(f.run(3.0).is_empty());
    assert!(f.managed().is_empty());
}

#[test]
fn cancel_and_timeout_do_not_import() {
    let mut f = Fixture::new();
    f.assistant
        .begin_screenshot_session(SessionRequest::default());
    f.assistant.cancel_screenshot_session();
    f.write("截图-canceled.png", PNG_B);
    assert!(f.run(2.0).is_empty());

    f.assistant.begin_screenshot_session(SessionRequest {
        duration: Duration::from_millis(100),
        ..SessionRequest::default()
    });
    f.run(0.8);
    f.write("截图-expired.png", PNG_B);
    assert!(f.run(2.0).is_empty());
    assert!(f.managed().is_empty());
}

#[test]
fn new_session_imports_a_different_screenshot() {
    let mut f = Fixture::new();
    f.assistant
        .begin_screenshot_session(SessionRequest::default());
    f.write("截图-one.png", PNG_A);
    assert_eq!(f.run(2.4).len(), 1);
    f.assistant
        .begin_screenshot_session(SessionRequest::default());
    f.write("截图-two.png", PNG_B);
    assert_eq!(f.run(2.4).len(), 1);
    assert_eq!(f.managed().len(), 2);
}

#[test]
fn existing_session_ignores_second_begin_unless_restart() {
    let mut f = Fixture::new();
    f.assistant
        .begin_screenshot_session(SessionRequest::default());
    f.write("截图-before-restart.png", PNG_A);
    f.run(0.4);
    // 非重启：忽略，基线不变，文件照常导入
    f.assistant
        .begin_screenshot_session(SessionRequest::default());
    assert_eq!(f.run(2.0).len(), 1);
    // 重启：新基线把已有文件排除
    f.assistant
        .begin_screenshot_session(SessionRequest::default());
    f.write("截图-x.png", PNG_B);
    f.assistant.begin_screenshot_session(SessionRequest {
        restart: true,
        ..SessionRequest::default()
    });
    assert!(f.run(2.0).is_empty());
}

#[test]
fn toolbar_starts_session_and_disappearing_shortens_deadline() {
    let mut f = Fixture::new();
    f.assistant.screenshot_toolbar_changed(true);
    assert!(f.assistant.screenshot_session_active());
    f.assistant.screenshot_toolbar_changed(false);
    f.run(29.0);
    assert!(f.assistant.screenshot_session_active());
    f.run(2.0);
    assert!(!f.assistant.screenshot_session_active());
}

fn snapshot(count: i64, types: &[&str], png: Option<&[u8]>) -> ClipboardSnapshot {
    ClipboardSnapshot {
        change_count: count,
        types: types.iter().map(|t| t.to_string()).collect(),
        png: png.map(<[u8]>::to_vec),
    }
}

#[test]
fn clipboard_outside_session_is_ignored() {
    let mut f = Fixture::new();
    f.env.set_clipboard_target(true);
    assert!(f
        .assistant
        .screenshot_clipboard_changed(&snapshot(1, &["public.png"], Some(PNG_A)))
        .is_none());
    assert!(f.managed().is_empty());
}

#[test]
fn clipboard_plain_png_imported_when_clipboard_requested() {
    let mut f = Fixture::new();
    f.assistant.begin_screenshot_session(SessionRequest {
        clipboard_requested: Some(true),
        ..SessionRequest::default()
    });
    let name = f
        .assistant
        .screenshot_clipboard_changed(&snapshot(2, &["public.png"], Some(PNG_A)))
        .expect("应导入");
    assert!(name.starts_with("截图-") && name.ends_with(".png"));
    assert_eq!(fs::read(f.root.files_dir().join(&name)).unwrap(), PNG_A);
    // 名字里是 Unix 秒
    let secs = name.trim_start_matches("截图-").trim_end_matches(".png");
    assert_eq!(secs, "1794651300");
}

#[test]
fn ordinary_copied_image_not_imported_in_file_mode() {
    let mut f = Fixture::new();
    f.assistant.begin_screenshot_session(SessionRequest {
        clipboard_requested: Some(false),
        ..SessionRequest::default()
    });
    assert!(f
        .assistant
        .screenshot_clipboard_changed(&snapshot(3, &["public.png"], Some(PNG_B)))
        .is_none());
    assert!(f.managed().is_empty());
}

#[test]
fn screencapture_marked_clipboard_is_imported_even_in_file_mode() {
    let mut f = Fixture::new();
    f.assistant
        .begin_screenshot_session(SessionRequest::default());
    let got = f.assistant.screenshot_clipboard_changed(&snapshot(
        5,
        &["public.png", "com.apple.screencapture.thing"],
        Some(PNG_A),
    ));
    assert!(got.is_some());
}

#[test]
fn clipboard_duplicate_is_deduped_persistently() {
    let mut f = Fixture::new();
    let request = SessionRequest {
        clipboard_requested: Some(true),
        ..SessionRequest::default()
    };
    f.assistant.begin_screenshot_session(request);
    assert!(f
        .assistant
        .screenshot_clipboard_changed(&snapshot(2, &["public.png"], Some(PNG_A)))
        .is_some());
    f.assistant.cancel_screenshot_session();
    f.assistant.begin_screenshot_session(request);
    assert!(f
        .assistant
        .screenshot_clipboard_changed(&snapshot(4, &["public.png"], Some(PNG_A)))
        .is_none());
    // 重启后仍去重
    f.assistant = f.open();
    f.assistant.begin_screenshot_session(request);
    assert!(f
        .assistant
        .screenshot_clipboard_changed(&snapshot(6, &["public.png"], Some(PNG_A)))
        .is_none());
}

#[test]
fn undecodable_clipboard_is_not_imported() {
    let mut f = Fixture::new();
    f.assistant.begin_screenshot_session(SessionRequest {
        clipboard_requested: Some(true),
        ..SessionRequest::default()
    });
    assert!(f
        .assistant
        .screenshot_clipboard_changed(&snapshot(2, &["public.png"], Some(b"not an image")))
        .is_none());
}

#[test]
fn unreadable_ledger_pauses_with_status() {
    let f = Fixture::new();
    fs::write(f.root.screenshot_ledger(), "{ not json").unwrap();
    let mut a = f.open();
    assert_eq!(
        a.screenshot_status(),
        "截图记录无法读取，已暂停自动挂载；可用 ⌘V"
    );
    a.begin_screenshot_session(SessionRequest::default());
    assert!(!a.screenshot_session_active());
}

#[test]
fn swift_format_ledger_roundtrips() {
    let mut f = Fixture::new();
    let swift = r#"[{"identifiers":["file:16777234:12345:1760000000:123456789","sha256:ab12"],"source":"\/Users\/x\/Desktop\/截屏.png","processedAt":770000000.5},{"identifiers":["sha256:cd34"],"source":"system-screenshot-clipboard","processedAt":770000100}]"#;
    fs::write(f.root.screenshot_ledger(), swift).unwrap();
    f.assistant = f.open();
    // 读入后触发一次落账（导入一张新截图），旧记录必须原样保留
    f.assistant.begin_screenshot_session(SessionRequest {
        clipboard_requested: Some(true),
        ..SessionRequest::default()
    });
    assert!(f
        .assistant
        .screenshot_clipboard_changed(&snapshot(2, &["public.png"], Some(PNG_A)))
        .is_some());
    let written: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(f.root.screenshot_ledger()).unwrap()).unwrap();
    let original: serde_json::Value = serde_json::from_str(swift).unwrap();
    let arr = written.as_array().unwrap();
    assert_eq!(arr.len(), 3);
    assert_eq!(arr[0], original[0]);
    assert_eq!(arr[1], original[1]);
    assert_eq!(
        arr[2]["identifiers"][0].as_str().unwrap().len(),
        "sha256:".len() + 64
    );
    assert_eq!(arr[2]["source"], "system-screenshot-clipboard");
    // 旧记录里的内容键仍起去重作用：登记过的身份不导入
    f.assistant = f.open();
    f.assistant
        .begin_screenshot_session(SessionRequest::default());
    f.env
        .write_file(&f.incoming.join("截图-x.png"), PNG_A, f.now(), false);
    assert!(f.run(2.4).is_empty());
}

#[cfg(unix)]
#[test]
fn repeated_failed_screenshot_imports_never_create_numbered_copies() {
    let mut f = Fixture::new();
    f.assistant
        .begin_screenshot_session(SessionRequest::default());
    f.write("截图-x.png", PNG_A);
    // 访问记录文件变成目录：导入的最后一步必然失败
    fs::create_dir(f.root.files_dir().join(".access-history.json")).unwrap();
    assert!(f.run(10.0).is_empty());
    assert!(
        f.managed().is_empty(),
        "失败的导入不得留下副本：{:?}",
        f.managed()
    );
    assert_eq!(
        f.assistant.screenshot_status(),
        "本次截图导入失败，可用 ⌘V 重试"
    );
}
