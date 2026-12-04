//! e2e 场景·经吊栏卡片打开后，真实输入法能在编辑窗口里组字上屏（主人真机缺陷：单击卡片打开文件后，
//! 用中文输入法打拼音，候选条一闪即逝、文字不上屏；英文正常）。
//!
//! 走真实输入法的完整路径：按键事件只在本进程内构造（`CGEvent` 包成 `NSEvent`，不投递到系统事件流），
//! 放进本应用事件队列，由事件循环经 `NSApplication sendEvent:` → 编辑窗口 → `interpretKeyEvents` →
//! `NSTextInputContext` → 当前真实输入法。不切换、不修改系统输入源。
//!
//! 步骤：
//! 1. 对照：本应用在后台、没有吊栏时直接打开文件（已知可用的路径），打 `ni`；输入源对合成按键不组字
//!    （不是中文输入法、处于英文模式等）或窗口无法成为 key（屏幕锁定）时登记未验证项并结束。
//! 2. 被测：本应用在后台，经触发角展开吊栏（吊栏成为 key），以单击卡片的同一动作打开三个文件（没有
//!    已开的编辑窗口），打 `nihao`：应出现标记文本（拼音）；按空格选词：应上屏汉字、不留拼音。
//!
//! 需要本应用短暂成为前台（约 3 秒）；结束后退回后台，前台还给原来的应用。

use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSEvent, NSTextInputClient, NSTextView, NSWindow};
use objc2_core_graphics::CGEvent;
use objc2_foundation::NSRange;

use super::{ensure, E2e, E2eResult};
use crate::editor::{self, BatchOpen, CardAction};

const FILES: [&str; 3] = ["imef-a.md", "imef-b.md", "imef-c.md"];
const TARGET: &str = "imef-c.md";
const BASE: &str = "开头";
const ITEM: &str = "经吊栏卡片打开后真实输入法组字上屏";
/// 按键间隔（秒）。
const KEY_GAP: f64 = 0.12;
/// 窗口成为 key 后、开始打字前的等待（秒）。
const SETTLE: f64 = 0.3;

pub fn run(e: &mut E2e) -> E2eResult {
    let result = scenario(e);
    close_all(e);
    let _ = e.clear_files();
    e.app(crate::trigger::park_pointer_for_e2e);
    e.app(crate::app::actions::hide_shelf);
    super::open_edit::settle_inactive(e);
    result
}

fn close_all(e: &E2e) {
    for name in FILES {
        if let Some(window) = e.app(|app| app.editors.window(name)) {
            // 先结束可能残留的组字，避免关闭时把拼音存盘。
            window.makeFirstResponder(None);
            window.performClose(None);
        }
    }
    e.wait_until(2.0, |app| FILES.iter().all(|n| !app.editors.has_window(n)));
}

/// 虚拟键码（ANSI 布局）。
fn key_code(c: char) -> u16 {
    match c {
        'n' => 45,
        'i' => 34,
        'h' => 4,
        'a' => 0,
        'o' => 31,
        ' ' => 49,
        '\u{1b}' => 53,
        _ => unreachable!("未定义的测试按键 {c:?}"),
    }
}

/// 在本进程内构造一次按下与抬起，放进本应用事件队列（不投递到系统事件流），再推进事件循环分发。
pub(super) fn press(e: &E2e, mtm: MainThreadMarker, c: char) {
    let nsapp = NSApplication::sharedApplication(mtm);
    for down in [true, false] {
        let event = CGEvent::new_keyboard_event(None, key_code(c), down)
            .and_then(|cg| NSEvent::eventWithCGEvent(&cg));
        if let Some(event) = event {
            nsapp.postEvent_atStart(&event, false);
        }
    }
    e.spin(KEY_GAP);
}

pub(super) fn type_keys(e: &E2e, mtm: MainThreadMarker, keys: &str) {
    for c in keys.chars() {
        press(e, mtm, c);
    }
}

/// 窗口是否为 key 且本应用是前台应用。
pub(super) fn focused(mtm: MainThreadMarker, window: &NSWindow) -> bool {
    NSApplication::sharedApplication(mtm).isActive() && window.isKeyWindow()
}

fn text_of(view: &NSTextView) -> String {
    view.string().to_string()
}

fn open_target_view(
    e: &E2e,
) -> Result<
    (
        objc2::rc::Retained<NSWindow>,
        objc2::rc::Retained<NSTextView>,
    ),
    String,
> {
    let window = e
        .app(|app| app.editors.window(TARGET))
        .ok_or("应有目标文件的窗口")?;
    let view = e
        .app(|app| app.editors.text_view(TARGET))
        .ok_or("目标应是文本窗口")?;
    Ok((window, view))
}

fn scenario(e: &E2e) -> E2eResult {
    let mtm = MainThreadMarker::new().ok_or("e2e 必须在主线程")?;
    e.clear_files()?;
    for name in FILES {
        e.seed_file(name, BASE)?;
    }
    if e.screen_locked() {
        e.unverified(ITEM, "屏幕已锁定，窗口无法成为 key");
        return Ok(());
    }

    // 1. 对照：已知可用的打开路径下，当前输入源是否对合成按键组字。
    super::open_edit::settle_inactive(e);
    e.app(|app| editor::open_file(app, TARGET));
    let (window, view) = open_target_view(e)?;
    if !e.wait_until(2.0, |_| focused(mtm, &window)) {
        e.unverified(ITEM, "对照：编辑窗口无法成为前台 key 窗口");
        return Ok(());
    }
    // 给输入法会话一点建立时间（被测步骤同样等待）。
    e.spin(SETTLE);
    let source = view
        .inputContext()
        .and_then(|c| c.selectedKeyboardInputSource())
        .map(|s| s.to_string())
        .unwrap_or_else(|| "未知".into());
    type_keys(e, mtm, "ni");
    let composes = view.hasMarkedText();
    press(e, mtm, '\u{1b}');
    if view.hasMarkedText() {
        view.unmarkText();
    }
    close_all(e);
    if !composes {
        e.unverified(
            ITEM,
            &format!("当前输入源 {source} 对合成按键不组字（不是中文输入法或处于英文模式），无法走真实输入法路径"),
        );
        return Ok(());
    }

    // 2. 被测：本应用在后台，经触发角展开吊栏（吊栏成为 key），以单击卡片的同一动作批量打开。
    e.seed_file(TARGET, BASE)?;
    super::open_edit::settle_inactive(e);
    super::single_click::expand_shelf(e)?;
    editor::push_card_action(CardAction::Open(BatchOpen {
        names: FILES.iter().map(|s| s.to_string()).collect(),
        selected: TARGET.to_string(),
    }));
    ensure!(
        e.wait_until(2.0, |app| app.editors.has_window(TARGET)),
        "单击卡片后应打开 {TARGET}"
    );
    let (window, view) = open_target_view(e)?;
    ensure!(
        e.wait_until(2.0, |_| focused(mtm, &window)),
        "单击卡片打开后，编辑窗口应是前台 key 窗口"
    );
    e.spin(SETTLE);
    view.setSelectedRange(NSRange::new(BASE.chars().count(), 0));
    type_keys(e, mtm, "nihao");
    let (text, marked) = (text_of(&view), view.hasMarkedText());
    ensure!(
        marked && text.len() > BASE.len(),
        "经吊栏卡片打开后打拼音（输入源 {source}）：文本里应有输入法的标记文本，实际 {text:?} 标记 {marked}"
    );
    press(e, mtm, ' ');
    e.spin(0.2);
    let (text, marked) = (text_of(&view), view.hasMarkedText());
    ensure!(
        !marked
            && text.starts_with(BASE)
            && text.chars().count() > BASE.chars().count()
            && !text.chars().any(|c| c.is_ascii_alphabetic()),
        "按空格选词后应上屏汉字、不留拼音（输入源 {source}）：实际 {text:?} 标记 {marked}"
    );
    Ok(())
}
