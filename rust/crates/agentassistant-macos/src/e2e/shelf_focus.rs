//! e2e 场景·吊栏与编辑窗口的键盘焦点（任务单 19，规格“v1.6 增量”）。
//!
//! - [`run_composing`]：本应用的编辑窗口正在用输入法组字时，经三种入口（触发角、吊栏快捷键的处理函数、
//!   菜单栏图标的处理函数）展开吊栏：吊栏可见但不是 key，编辑窗口仍是 key，标记文本保留，继续按键能上屏。
//!   按键走真实输入法路径（见 `ime_focus.rs`：本进程内构造 `CGEvent` 包成 `NSEvent` 投进本应用事件队列，
//!   不投递到系统事件流，不切换输入源）；当前输入源对合成按键不组字时登记未验证项。
//!
//! - [`run_return`]：编辑窗口持有焦点、未组字时展开吊栏（吊栏成为 key），随后经自动收起、Esc、外部点击
//!   各收起一次：编辑窗口应重新成为 key，随后的按键直接进入文本。Esc 与外部点击调用监视回调使用的同一组
//!   处理函数（e2e 注入指针期间监视回调忽略真实键鼠事件），自动收起由受控时钟推进 3 秒后采样。
//!
//! - [`run_background`]：展开前键盘焦点在其他应用（本应用在后台、编辑窗口开着）时，吊栏经三种方式收起
//!   都不激活本应用、不让编辑窗口成为 key（沿用“吊栏展开不应激活本应用”的观测方式）。
//!
//! 需要本应用短暂成为前台；结束后退回后台，前台还给原来的应用。快捷键与菜单栏图标都经 e2e 专用触发入口
//! 调用同一处理函数，不注册真实组合、不合成系统级事件。

use agentassistant_core::shelf_policy::{Point, TriggerCorner};
use objc2::rc::Retained;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSScreen, NSTextInputClient, NSTextView, NSWindow};
use objc2_foundation::NSRange;

use super::ime_focus::{focused, press, type_keys};
use super::{ensure, E2e, E2eResult};
use crate::app::actions;
use crate::editor;
use crate::hotkeys::{self, HotkeyRole};
use crate::trigger;

const TARGET: &str = "shelf-focus.md";
const BASE: &str = "开头";
const ITEM_COMPOSING: &str = "编辑窗口组字时展开吊栏不抢焦点（真实输入法路径）";
const ITEM_RETURN: &str = "吊栏收起后把键盘焦点还给编辑窗口";
const ITEM_BACKGROUND: &str = "焦点在其他应用时吊栏收起不激活本应用";
/// 自动收起等待时长（秒），与核心常量一致。
const DISMISS_SECONDS: f64 = 3.0;

/// 收起吊栏的三种方式。
#[derive(Debug, Clone, Copy)]
enum Collapse {
    /// 指针离开吊栏 3 秒后自动收起。
    Auto,
    /// 吊栏内按 Esc。
    Escape,
    /// 点击吊栏以外的位置。
    OutsideClick,
}

impl Collapse {
    const ALL: [Collapse; 3] = [Collapse::Auto, Collapse::Escape, Collapse::OutsideClick];

    fn label(self) -> &'static str {
        match self {
            Collapse::Auto => "自动收起",
            Collapse::Escape => "Esc",
            Collapse::OutsideClick => "外部点击",
        }
    }
}

/// 按给定方式收起吊栏（吊栏应可见）。
fn collapse(e: &E2e, how: Collapse) -> E2eResult {
    match how {
        Collapse::Auto => {
            let (center, _) = spots(e);
            park(e, center);
            e.advance_clock(DISMISS_SECONDS + 0.1);
            park(e, center);
        }
        Collapse::Escape => {
            let consumed = e.app(|app| trigger::handle_key_down(app, 53, true));
            ensure!(consumed, "吊栏内按 Esc 应被吊栏消费");
        }
        Collapse::OutsideClick => {
            e.app(|app| trigger::handle_click(app, trigger::ClickTarget::Other));
        }
    }
    ensure!(
        !e.app(|app| app.shelf.is_visible()),
        "{}后吊栏应收起",
        how.label()
    );
    Ok(())
}

/// 展开吊栏的三种入口。
#[derive(Debug, Clone, Copy)]
enum Entrance {
    /// 鼠标进入触发角（注入指针 + 事件泵采样钩子）。
    Corner,
    /// 吊栏快捷键按下时的处理函数。
    Hotkey,
    /// 菜单栏图标左键的处理函数。
    StatusItem,
}

impl Entrance {
    const ALL: [Entrance; 3] = [Entrance::Corner, Entrance::Hotkey, Entrance::StatusItem];

    fn label(self) -> &'static str {
        match self {
            Entrance::Corner => "触发角",
            Entrance::Hotkey => "吊栏快捷键",
            Entrance::StatusItem => "菜单栏图标",
        }
    }
}

/// 主屏中央与左上角（触发角）。
fn spots(e: &E2e) -> (Point, Point) {
    e.app(|app| {
        let f = NSScreen::mainScreen(app.mtm).map(|s| s.frame()).unwrap();
        (
            Point {
                x: f.origin.x + f.size.width / 2.0,
                y: f.origin.y + f.size.height / 2.0,
            },
            Point {
                x: f.origin.x + 5.0,
                y: f.origin.y + f.size.height - 5.0,
            },
        )
    })
}

/// 注入指针并立即采样一次（与事件泵定时器调用同一个钩子）。
fn park(e: &E2e, point: Point) {
    e.app(|app| {
        app.trigger.inject_pointer(Some((point, false)));
        trigger::tick(app);
    });
}

/// 经给定入口展开吊栏（吊栏应在收起状态）。结束时指针停在吊栏内，受控时钟冻结时不会自动收起。
fn expand(e: &E2e, entrance: Entrance) -> E2eResult {
    let (center, corner) = spots(e);
    park(e, center);
    match entrance {
        Entrance::Corner => {
            e.app(|app| app.assistant.set_trigger_corner(TriggerCorner::TopLeft));
            park(e, corner);
        }
        Entrance::Hotkey => e.app(|app| hotkeys::trigger_for_e2e(app, HotkeyRole::Shelf)),
        Entrance::StatusItem => e.app(crate::tray::left_click_for_e2e),
    }
    ensure!(
        e.app(|app| app.shelf.is_visible()),
        "经{}展开后吊栏应可见",
        entrance.label()
    );
    let panel = e.app(|app| app.shelf.panel_frame());
    park(
        e,
        Point {
            x: panel.x + panel.width / 2.0,
            y: panel.y + panel.height / 2.0,
        },
    );
    Ok(())
}

/// 编辑窗口与其文本视图。
type Editor = (Retained<NSWindow>, Retained<NSTextView>);

fn target(e: &E2e) -> Result<Editor, String> {
    let window = e
        .app(|app| app.editors.window(TARGET))
        .ok_or("应有目标文件的窗口")?;
    let view = e
        .app(|app| app.editors.text_view(TARGET))
        .ok_or("目标应是文本窗口")?;
    Ok((window, view))
}

/// 放弃可能残留的组字（不上屏），文本恢复为 `BASE`、光标在末尾。
fn reset_text(view: &NSTextView) {
    if view.hasMarkedText() {
        if let Some(ctx) = view.inputContext() {
            ctx.discardMarkedText();
        }
        view.unmarkText();
    }
    view.setString(&objc2_foundation::NSString::from_str(BASE));
    view.setSelectedRange(NSRange::new(BASE.chars().count(), 0));
}

fn cleanup(e: &E2e, view: Option<&NSTextView>) {
    if let Some(view) = view {
        reset_text(view);
    }
    e.app(actions::hide_shelf);
    if let Some(window) = e.app(|app| app.editors.window(TARGET)) {
        window.makeFirstResponder(None);
        window.performClose(None);
    }
    e.wait_until(2.0, |app| !app.editors.has_window(TARGET));
    let _ = e.clear_files();
    e.resume_clock();
    e.app(crate::trigger::park_pointer_for_e2e);
    super::open_edit::settle_inactive(e);
}

/// 打开目标文件并让它成为前台 key 窗口。输出：窗口与文本视图；无法成为 key 时为 `None`（已登记未验证项）。
fn open_focused(e: &E2e, mtm: MainThreadMarker, item: &str) -> Result<Option<Editor>, String> {
    e.clear_files()?;
    e.seed_file(TARGET, BASE)?;
    if e.screen_locked() {
        e.unverified(item, "屏幕已锁定，窗口无法成为 key");
        return Ok(None);
    }
    super::open_edit::settle_inactive(e);
    e.app(|app| editor::open_file(app, TARGET));
    let (window, view) = target(e)?;
    if !e.wait_until(2.0, |_| focused(mtm, &window)) {
        e.unverified(item, "编辑窗口无法成为前台 key 窗口");
        return Ok(None);
    }
    e.spin(0.3);
    view.setSelectedRange(NSRange::new(BASE.chars().count(), 0));
    Ok(Some((window, view)))
}

/// 组字时展开吊栏不抢焦点（任务单 19 验收 1）。
pub fn run_composing(e: &mut E2e) -> E2eResult {
    let mtm = MainThreadMarker::new().ok_or("e2e 必须在主线程")?;
    e.freeze_clock();
    let opened = open_focused(e, mtm, ITEM_COMPOSING)?;
    let result = match &opened {
        Some((window, view)) => composing_rounds(e, mtm, window, view),
        None => Ok(()),
    };
    cleanup(e, opened.as_ref().map(|(_, v)| &**v));
    result
}

fn composing_rounds(
    e: &E2e,
    mtm: MainThreadMarker,
    window: &NSWindow,
    view: &NSTextView,
) -> E2eResult {
    let source = view
        .inputContext()
        .and_then(|c| c.selectedKeyboardInputSource())
        .map(|s| s.to_string())
        .unwrap_or_else(|| "未知".into());
    for entrance in Entrance::ALL {
        let label = entrance.label();
        reset_text(view);
        type_keys(e, mtm, "ni");
        if !view.hasMarkedText() {
            e.unverified(
                ITEM_COMPOSING,
                &format!(
                    "{label}一轮：当前输入源 {source} 对合成按键不组字（不是中文输入法或处于英文模式），实际 {:?}",
                    view.string().to_string()
                ),
            );
            return Ok(());
        }
        expand(e, entrance)?;
        // key 变化由窗口服务器异步落定：给足时间再断言。
        e.spin(0.3);
        let (shelf_key, window_key) = (e.app(|app| app.shelf.is_key()), window.isKeyWindow());
        ensure!(
            !shelf_key && window_key,
            "组字时经{label}展开吊栏：吊栏不应成为 key、编辑窗口应仍是 key，实际吊栏 key {shelf_key} 编辑窗口 key {window_key}"
        );
        ensure!(
            view.hasMarkedText(),
            "组字时经{label}展开吊栏：标记文本应保留，实际 {:?}",
            view.string().to_string()
        );
        type_keys(e, mtm, "hao");
        press(e, mtm, ' ');
        e.spin(0.2);
        let (text, marked) = (view.string().to_string(), view.hasMarkedText());
        ensure!(
            !marked
                && text.starts_with(BASE)
                && text.chars().count() > BASE.chars().count()
                && !text.chars().any(|c| c.is_ascii_alphabetic()),
            "组字时经{label}展开吊栏后继续打字，按空格应上屏汉字、不留拼音（输入源 {source}）：实际 {text:?} 标记 {marked}"
        );
        e.app(actions::hide_shelf);
        ensure!(
            focused(mtm, window),
            "经{label}展开的吊栏收起后编辑窗口应仍是 key"
        );
    }
    Ok(())
}

/// 收起后把键盘焦点还给编辑窗口（任务单 19 验收 2）。
pub fn run_return(e: &mut E2e) -> E2eResult {
    let mtm = MainThreadMarker::new().ok_or("e2e 必须在主线程")?;
    e.freeze_clock();
    let opened = open_focused(e, mtm, ITEM_RETURN)?;
    let result = match &opened {
        Some((window, view)) => return_rounds(e, mtm, window, view),
        None => Ok(()),
    };
    cleanup(e, opened.as_ref().map(|(_, v)| &**v));
    result
}

fn return_rounds(
    e: &E2e,
    mtm: MainThreadMarker,
    window: &NSWindow,
    view: &NSTextView,
) -> E2eResult {
    for how in Collapse::ALL {
        let label = how.label();
        reset_text(view);
        expand(e, Entrance::Hotkey)?;
        ensure!(
            e.wait_until(2.0, |app| app.shelf.is_key()),
            "编辑窗口未组字时展开吊栏，吊栏应成为 key（{label}一轮）"
        );
        collapse(e, how)?;
        e.spin(0.3);
        ensure!(
            focused(mtm, window),
            "吊栏经{label}收起后，编辑窗口应重新成为 key，实际 key {}",
            window.isKeyWindow()
        );
        type_keys(e, mtm, "ni");
        let (text, marked) = (view.string().to_string(), view.hasMarkedText());
        ensure!(
            marked || text != BASE,
            "吊栏经{label}收起后按键应直接进入文本，实际 {text:?} 标记 {marked}"
        );
    }
    Ok(())
}

/// 展开前焦点在其他应用时，收起后不激活本应用（任务单 19 验收 3，回归断言）。
pub fn run_background(e: &mut E2e) -> E2eResult {
    let mtm = MainThreadMarker::new().ok_or("e2e 必须在主线程")?;
    e.freeze_clock();
    let opened = open_focused(e, mtm, ITEM_BACKGROUND)?;
    let result = match &opened {
        Some((window, _)) => background_rounds(e, window),
        None => Ok(()),
    };
    cleanup(e, opened.as_ref().map(|(_, v)| &**v));
    result
}

fn background_rounds(e: &E2e, window: &NSWindow) -> E2eResult {
    // 本应用退到后台：键盘焦点交还其他应用，编辑窗口仍开着。
    super::open_edit::settle_inactive(e);
    if e.activated_since(e.activation_mark()) {
        e.unverified(ITEM_BACKGROUND, "本应用无法退到后台");
        return Ok(());
    }
    for how in Collapse::ALL {
        let label = how.label();
        let mark = e.activation_mark();
        expand(e, Entrance::Hotkey)?;
        ensure!(
            e.wait_until(2.0, |app| app.shelf.is_key()),
            "焦点在其他应用时展开吊栏，吊栏应成为 key（{label}一轮）"
        );
        collapse(e, how)?;
        e.spin(0.3);
        ensure!(
            !e.activated_since(mark),
            "焦点在其他应用时吊栏经{label}收起，不应激活本应用"
        );
        ensure!(
            !window.isKeyWindow(),
            "焦点在其他应用时吊栏经{label}收起，编辑窗口不应成为 key"
        );
    }
    Ok(())
}
