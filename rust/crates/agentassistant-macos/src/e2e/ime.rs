//! e2e 场景·中文输入法组字期间不跳字（主人真机反馈：打开标签页后中文输入法跳字，英文不会）。
//!
//! 在装配好的真实应用、真实编辑窗口（三个标签）里，用 NSTextInputClient 方法模拟输入法：
//! `setMarkedText:selectedRange:replacementRange:` 逐字母更新拼音（标记文本），停顿选词，
//! `insertText:replacementRange:` 上屏汉字；组字期间穿插事件泵周期、自动保存防抖到期（0.35 秒）、
//! 热重载检查（0.5 秒）、另一个标签的文件被外部改写。英文（逐字 `insertText`）作对照。
//! 断言：标记文本在停顿后仍在、光标不跳；磁盘上从不出现未上屏的拼音；最终窗口文本与磁盘都是
//! “英文 + 上屏汉字”，放弃的组字不留痕迹；组字期间别的标签照常热重载。
//!
//! 打开标签后本应用退到后台（见 `scenario`），避免键盘前的人打的字进入测试窗口。

use objc2::msg_send;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSTextInputClient, NSTextView};
use objc2_foundation::{NSNotFound, NSRange, NSString};

use super::{ensure, E2e, E2eResult};
use crate::editor;

/// 三个标签；在最后打开（被选中）的那个里输入。
const FILES: [&str; 3] = ["ime-a.md", "ime-b.md", "ime-c.md"];
const TARGET: &str = "ime-c.md";
const BASE: &str = "开头";
/// 按键间隔与选词停顿（停顿长于防抖保存与热重载间隔）。
const KEY_GAP: f64 = 0.12;
const PAUSE: f64 = 1.0;

pub fn run(e: &mut E2e) -> E2eResult {
    let result = scenario(e);
    for name in FILES {
        if let Some(window) = e.app(|app| app.editors.window(name)) {
            window.performClose(None);
        }
    }
    e.wait_until(2.0, |app| FILES.iter().all(|n| !app.editors.has_window(n)));
    let _ = e.clear_files();
    super::open_edit::settle_inactive(e);
    result
}

/// 输入法更新标记文本（拼音）：替换当前标记文本（没有则替换选区），选区在拼音末尾。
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

/// 输入法上屏（或英文键入一个字符）：替换当前标记文本或选区。
fn insert(view: &NSTextView, text: &str) {
    let text = NSString::from_str(text);
    let text: &AnyObject = &text;
    let replace = NSRange::new(NSNotFound as usize, 0);
    // SAFETY: 同上。
    let _: () = unsafe { msg_send![view, insertText: text, replacementRange: replace] };
}

fn disk(e: &E2e) -> String {
    std::fs::read_to_string(e.root().files_dir().join(TARGET)).unwrap_or_default()
}

/// 当前窗口文本、光标位置、是否有标记文本。
fn state(view: &NSTextView) -> (String, usize, bool) {
    (
        view.string().to_string(),
        view.selectedRange().location,
        view.hasMarkedText(),
    )
}

/// 磁盘内容只能是已上屏文本（或它尚未保存的前缀），不能含未上屏的拼音。
fn disk_has_no_pinyin(e: &E2e, committed: &str, step: &str) -> E2eResult {
    let now = disk(e);
    ensure!(
        committed.starts_with(&now),
        "{step}：磁盘不应含未上屏的拼音，实际 {now:?}，已上屏 {committed:?}"
    );
    Ok(())
}

/// 逐字母组一段拼音，停顿选词（期间防抖保存与热重载都会到期），再上屏汉字。
/// 输入：组字前已上屏的全文、拼音、上屏的汉字。每一步断言窗口与磁盘状态。
fn compose(e: &E2e, view: &NSTextView, committed: &str, pinyin: &str, hanzi: &str) -> E2eResult {
    for end in 1..=pinyin.len() {
        let typed = &pinyin[..end];
        set_marked(view, typed);
        e.spin(KEY_GAP);
        let expected = format!("{committed}{typed}");
        let (text, caret, marked) = state(view);
        ensure!(
            marked && text == expected && caret == expected.chars().count(),
            "组字“{typed}”后应保留标记文本、光标在末尾：期望 {expected:?}，实际 {text:?} 光标 {caret} 标记 {marked}"
        );
        disk_has_no_pinyin(e, committed, &format!("组字“{typed}”"))?;
    }
    e.spin(PAUSE);
    let expected = format!("{committed}{pinyin}");
    let (text, caret, marked) = state(view);
    ensure!(
        marked && text == expected && caret == expected.chars().count(),
        "选词停顿 {PAUSE} 秒后应保留标记文本：期望 {expected:?}，实际 {text:?} 光标 {caret} 标记 {marked}"
    );
    disk_has_no_pinyin(e, committed, "选词停顿")?;
    insert(view, hanzi);
    e.spin(KEY_GAP);
    let expected = format!("{committed}{hanzi}");
    let (text, caret, marked) = state(view);
    ensure!(
        !marked && text == expected && caret == expected.chars().count(),
        "上屏“{hanzi}”后：期望 {expected:?}，实际 {text:?} 光标 {caret} 标记 {marked}"
    );
    Ok(())
}

fn scenario(e: &E2e) -> E2eResult {
    e.clear_files()?;
    for name in FILES {
        e.seed_file(name, BASE)?;
    }
    for name in FILES {
        e.app(|app| editor::open_file(app, name));
        ensure!(
            e.wait_until(1.5, |app| app.editors.has_window(name)),
            "打开 {name} 失败"
        );
    }
    // 让本应用退到后台：打开文件会激活本应用并让编辑窗口成为 key，此时键盘前的人打的字会经真实输入法
    // 进入测试窗口（实测出现过“您”“那个”等）。退到后台后真实按键回到原来的前台应用；本场景直接调用
    // NSTextInputClient 方法，被测的防抖保存与热重载不看 key 状态，文本视图仍是窗口的第一响应者。
    super::open_edit::settle_inactive(e);
    e.spin(0.3);
    let window = e.app(|app| app.editors.window(TARGET)).ok_or("应有窗口")?;
    let tabs = window.tabGroup().map(|g| g.windows().count()).unwrap_or(0);
    ensure!(
        tabs == 3,
        "测试前提：三个文件应在同一标签组，实际 {tabs} 个标签"
    );
    let view = e
        .app(|app| app.editors.text_view(TARGET))
        .ok_or("应有文本窗口")?;
    ensure!(
        view.string().to_string() == BASE,
        "测试前提：窗口应载入 {BASE:?}，实际 {:?}",
        view.string().to_string()
    );
    view.setSelectedRange(NSRange::new(BASE.chars().count(), 0));

    // 英文对照：逐字键入，停顿后落盘。
    let mut committed = BASE.to_string();
    for ch in ["a", "b", "c"] {
        insert(&view, ch);
        committed.push_str(ch);
        e.spin(KEY_GAP);
    }
    e.spin(PAUSE);
    ensure!(
        view.string().to_string() == committed && disk(e) == committed,
        "英文对照：窗口与磁盘应为 {committed:?}，实际窗口 {:?} 磁盘 {:?}",
        view.string().to_string(),
        disk(e)
    );

    // 中文一：组字开始时没有未保存改动（热重载会检查这个窗口）。
    compose(e, &view, &committed, "nihao", "你好")?;
    committed.push_str("你好");

    // 中文二：上屏后紧接着组字，防抖保存在组字期间到期；同时另一个标签的文件被外部改写。
    std::fs::write(e.root().files_dir().join(FILES[0]), "外部写入")
        .map_err(|err| err.to_string())?;
    compose(e, &view, &committed, "shijie", "世界")?;
    committed.push_str("世界");
    ensure!(
        e.app(|app| app.editors.text_of(FILES[0])) == Some("外部写入".to_string()),
        "组字期间另一个标签应照常热重载，实际 {:?}",
        e.app(|app| app.editors.text_of(FILES[0]))
    );

    // 中文三：上屏后又组字，停顿后放弃（输入法清空标记文本），不应留下拼音。
    set_marked(&view, "xx");
    e.spin(PAUSE);
    disk_has_no_pinyin(e, &committed, "放弃前停顿")?;
    set_marked(&view, "");
    view.unmarkText();
    e.spin(PAUSE);

    let (text, caret, marked) = state(&view);
    ensure!(
        !marked && text == committed && caret == committed.chars().count(),
        "最终窗口应为 {committed:?}、光标在末尾，实际 {text:?} 光标 {caret} 标记 {marked}"
    );
    ensure!(
        e.wait_until(1.5, |_| disk(e) == committed),
        "最终磁盘应为 {committed:?}，实际 {:?}",
        disk(e)
    );
    Ok(())
}
