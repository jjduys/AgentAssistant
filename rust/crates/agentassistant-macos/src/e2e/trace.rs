//! e2e 场景·输入诊断追踪（`--trace-input <日志文件>`）：开启后打开编辑窗口、模拟输入法组字与上屏，
//! 日志文件应逐行记下带时间戳的输入法调用、文本改动、自动保存与轮询到的状态；关闭后不再写入。
//! 输入法调用直接经 NSTextInputClient 方法模拟（本应用在后台，不受键盘前真实按键干扰）。

use objc2::msg_send;
use objc2::runtime::AnyObject;
use objc2_app_kit::NSTextView;
use objc2_foundation::{NSNotFound, NSRange, NSString};

use super::{ensure, E2e, E2eResult};
use crate::{editor, input_trace};

const NAME: &str = "trace.md";

pub fn run(e: &mut E2e) -> E2eResult {
    let path = e.root().path().join("input-trace.log");
    let result = scenario(e, &path);
    input_trace::disable();
    if let Some(window) = e.app(|app| app.editors.window(NAME)) {
        window.performClose(None);
    }
    e.wait_until(2.0, |app| !app.editors.has_window(NAME));
    let _ = std::fs::remove_file(&path);
    let _ = e.clear_files();
    super::open_edit::settle_inactive(e);
    result
}

fn set_marked(view: &NSTextView, pinyin: &str) {
    let text = NSString::from_str(pinyin);
    let text: &AnyObject = &text;
    let caret = NSRange::new(pinyin.chars().count(), 0);
    let replace = NSRange::new(NSNotFound as usize, 0);
    // SAFETY: NSTextView 实现 NSTextInputClient；参数为 NSString 与有效范围。
    let _: () = unsafe {
        msg_send![view, setMarkedText: text, selectedRange: caret, replacementRange: replace]
    };
}

fn insert(view: &NSTextView, text: &str) {
    let text = NSString::from_str(text);
    let text: &AnyObject = &text;
    let replace = NSRange::new(NSNotFound as usize, 0);
    // SAFETY: 同上。
    let _: () = unsafe { msg_send![view, insertText: text, replacementRange: replace] };
}

fn scenario(e: &E2e, path: &std::path::Path) -> E2eResult {
    e.clear_files()?;
    e.seed_file(NAME, "开头")?;
    input_trace::enable(path)?;
    e.app(|app| editor::open_file(app, NAME));
    ensure!(
        e.wait_until(1.5, |app| app.editors.has_window(NAME)),
        "打开 {NAME} 失败"
    );
    super::open_edit::settle_inactive(e);
    let view = e
        .app(|app| app.editors.text_view(NAME))
        .ok_or("应有文本窗口")?;
    view.setSelectedRange(NSRange::new(2, 0));
    set_marked(&view, "ni");
    e.spin(0.3);
    insert(&view, "你");
    ensure!(
        e.wait_until(1.5, |app| app.editors.is_dirty(NAME) == Some(false)),
        "上屏后应自动保存"
    );
    input_trace::disable();
    let log = std::fs::read_to_string(path).map_err(|err| format!("读取追踪日志失败：{err}"))?;
    for expected in [
        " start ",
        " ime.setMarkedText \"ni\"",
        " ime.insertText \"你\"",
        " editor.textDidChange trace.md",
        " editor.save trace.md",
        " poll ",
        " window.become-key ",
    ] {
        ensure!(
            log.contains(expected),
            "追踪日志应含 {expected:?}，实际：\n{log}"
        );
    }
    ensure!(
        log.lines().all(|l| l
            .split(' ')
            .nth(1)
            .is_some_and(|t| t.starts_with('+') && t.ends_with('s'))),
        "每行应带本地时间与相对秒数，实际：\n{log}"
    );
    // 关闭后不再写入。
    let before = log.len();
    insert(&view, "好");
    e.spin(0.5);
    let after = std::fs::metadata(path)
        .map(|m| m.len() as usize)
        .unwrap_or(0);
    ensure!(
        after == before,
        "关闭追踪后日志不应再增长：{before} → {after}"
    );
    Ok(())
}
