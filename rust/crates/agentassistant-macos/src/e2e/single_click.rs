//! e2e 场景·单击吊栏卡片即打开（任务单 11，用户故事 75）。
//!
//! 与用户使用时相同的条件：吊栏经触发角真实展开（非激活面板、触发与收起采样照常运行），指针停在卡片上，
//! 向卡片投递一次合成的真实鼠标单击——在本进程内构造 `NSEvent`（按下、抬起各一个，windowNumber 为吊栏面板），
//! 放进本应用事件队列，由事件循环取出后经 `NSApplication sendEvent:` 分发；不直接调用卡片的处理函数，
//! 也不做任何系统级事件注入。断言一次单击即在编辑标签组中打开对应文档并选中它的标签。
//!
//! 覆盖三种单击：
//! 1. 本应用不在前台、吊栏是 key 窗口，单击文字卡片的摘录；
//! 2. 本应用在前台、另一个编辑窗口是 key 窗口（吊栏不是 key），单击图片卡片的缩略图；
//! 3. 同 2，单击文字卡片底部的文件名标签（已打开的文档切到它的标签）。
//!
//! 环境降级：屏幕锁定，或无法让编辑窗口取得 key（第 2、3 种的前提）时，经 `E2e::unverified` 以固定前缀行报告“未验证”并跳过对应单击，
//! 不算通过：验收脚本默认因此判不通过（见 `VALIDATION.md`）。

use agentassistant_core::shelf_policy::{Point, TriggerCorner};
use objc2::rc::Retained;
use objc2_app_kit::{
    NSApplication, NSEvent, NSEventModifierFlags, NSEventType, NSScreen, NSView, NSWindow,
};
use objc2_foundation::{NSPoint, NSProcessInfo};

use super::open_edit::settle_inactive;
use super::{ensure, E2e, E2eResult};
use crate::app::actions;
use crate::trigger;

/// 1×1 透明 PNG（能被 NSImage 解码）。
const TINY_PNG: [u8; 70] = [
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0xDA, 0x63, 0x64, 0x60, 0xF8, 0x5F,
    0x0F, 0x00, 0x02, 0x87, 0x01, 0x80, 0xEB, 0x47, 0xBA, 0x92, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

const TEXT_CARD: &str = "单击打开.md";
const IMAGE_CARD: &str = "单击打开.png";

pub fn run(e: &mut E2e) -> E2eResult {
    if e.screen_locked() {
        e.unverified("单击打开卡片", "屏幕已锁定，窗口服务器不投递点击");
        return Ok(());
    }
    let result = scenarios(e);
    cleanup(e);
    result
}

fn scenarios(e: &mut E2e) -> E2eResult {
    e.clear_files()?;
    e.seed_file(TEXT_CARD, "# 标题\n\n第一行正文\n第二行正文\n第三行正文")?;
    std::fs::write(e.root().files_dir().join(IMAGE_CARD), TINY_PNG)
        .map_err(|err| format!("写入图片失败：{err}"))?;
    e.freeze_clock();
    settle_inactive(e);
    single_click_opens(e, TEXT_CARD, Spot::Body, Focus::Shelf)?;
    single_click_opens(e, IMAGE_CARD, Spot::Body, Focus::Editor(TEXT_CARD))?;
    single_click_opens(e, TEXT_CARD, Spot::NameLabel, Focus::Editor(IMAGE_CARD))?;
    e.resume_clock();
    Ok(())
}

/// 单击落在卡片上的位置。
#[derive(Debug, Clone, Copy)]
enum Spot {
    /// 卡片中部：文字卡片的摘录、图片卡片的缩略图。
    Body,
    /// 底部文件名标签。
    NameLabel,
}

/// 单击前的 key 窗口。
#[derive(Debug, Clone, Copy)]
enum Focus {
    /// 吊栏展开后自己成为 key 窗口（`present` 里 `makeKeyWindow`）。
    Shelf,
    /// 吊栏展开后，给定文档的编辑窗口取得 key（用户刚在编辑窗口里，或关闭窗口后 AppKit 把 key 交给别的窗口）。
    Editor(&'static str),
}

/// 经触发角真实展开吊栏，按 `focus` 布置 key 窗口，对 `name` 的卡片在 `spot` 处单击一次，
/// 断言该文档在编辑标签组中打开且是选中的标签。
fn single_click_opens(e: &E2e, name: &str, spot: Spot, focus: Focus) -> E2eResult {
    let (center, corner) = e.app(|app| {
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
    });
    e.app(|app| app.assistant.set_trigger_corner(TriggerCorner::TopLeft));
    e.app(|app| app.shelf.hide());
    park(e, center, false);
    park(e, corner, false);
    ensure!(
        e.app(|app| app.shelf.is_visible()),
        "进入触发角后吊栏应展开"
    );
    // 让展开后的布局、key 状态与跟踪区稳定下来（与真人移到卡片上所需的时间相当）。
    e.spin(0.3);

    let (panel, view) = e
        .app(|app| {
            let card = app.shelf.cards().iter().find(|c| c.title() == name)?;
            let view: Retained<NSView> = card.view().into();
            let window = view.window()?;
            Some((window, view))
        })
        .ok_or(format!("吊栏上应有 {name} 的卡片"))?;
    // 单击位置：卡片坐标 → 窗口坐标 → 屏幕坐标。
    let bounds = view.bounds();
    let local = match spot {
        Spot::Body => NSPoint::new(bounds.size.width / 2.0, bounds.size.height / 2.0 + 6.0),
        Spot::NameLabel => NSPoint::new(20.0, 7.0),
    };
    let in_window = view.convertPoint_toView(local, None);
    let on_screen = panel.convertPointToScreen(in_window);
    // 指针停在卡片上（与真人一样），触发与收起采样继续运行。
    park(
        e,
        Point {
            x: on_screen.x,
            y: on_screen.y,
        },
        false,
    );

    if let Focus::Editor(other) = focus {
        let window = e
            .app(|app| app.editors.window(other))
            .ok_or(format!("{other} 的编辑窗口应仍然打开"))?;
        window.makeKeyWindow();
        if !e.wait_until(1.0, |_| window.isKeyWindow() && !panel.isKeyWindow()) {
            e.unverified(
                &format!("单击 {name}（{spot:?}，{focus:?}）"),
                "编辑窗口无法取得 key",
            );
            return Ok(());
        }
    }

    let hit = panel
        .contentView()
        // 内容视图铺满窗口、原点为 0：其父视图坐标即窗口坐标。
        .and_then(|content| content.hitTest(in_window))
        .map(|v| v.class().name().to_string_lossy().into_owned())
        .unwrap_or_else(|| "<无>".into());
    let shelf_key = panel.isKeyWindow();
    println!("e2e: 单击 {name}（{spot:?}，{focus:?}）：命中视图 {hit}，吊栏 key={shelf_key}");

    click_once(e, &panel, in_window);
    ensure!(
        e.wait_until(1.5, |app| app.editors.has_window(name)),
        "单击一次吊栏上的 {name} 卡片（{spot:?}，{focus:?}）应打开该文档（命中视图 {hit}，单击前吊栏 key={shelf_key}，吊栏可见={}）",
        e.app(|app| app.shelf.is_visible())
    );
    let window = e.app(|app| app.editors.window(name)).unwrap();
    let selected = || {
        window
            .tabGroup()
            .and_then(|g| g.selectedWindow())
            .is_some_and(|s| std::ptr::eq(&*s, &*window))
    };
    ensure!(
        e.wait_until(1.5, |_| selected()),
        "{name} 应是编辑标签组中选中的标签（标签数 {}）",
        window.tabbedWindows().map_or(1, |w| w.len())
    );
    Ok(())
}

/// 投递一次单击：按下与抬起两个合成 NSEvent 依次放进本应用事件队列，
/// 由 [`E2e::spin`] 取出并经 `NSApplication sendEvent:` 分发（视图在 mouseDown 里若进入跟踪循环，
/// 会自己从队列取到抬起事件，与真实点击一致）。
fn click_once(e: &E2e, window: &NSWindow, in_window: NSPoint) {
    let nsapp = NSApplication::sharedApplication(objc2::MainThreadMarker::new().unwrap());
    let now = NSProcessInfo::processInfo().systemUptime();
    let number = window.windowNumber();
    let make = |kind: NSEventType, at: f64| {
        NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind,
            in_window,
            NSEventModifierFlags::empty(),
            at,
            number,
            None,
            0,
            1,
            if kind == NSEventType::LeftMouseDown { 1.0 } else { 0.0 },
        )
        .expect("构造鼠标事件")
    };
    let down = make(NSEventType::LeftMouseDown, now);
    let up = make(NSEventType::LeftMouseUp, now + 0.08);
    nsapp.postEvent_atStart(&down, false);
    nsapp.postEvent_atStart(&up, false);
    e.spin(0.2);
}

/// 注入指针状态并立即采样一次（与事件泵定时器调用同一个钩子）。
fn park(e: &E2e, point: Point, mouse_down: bool) {
    e.app(|app| {
        app.trigger.inject_pointer(Some((point, mouse_down)));
        trigger::tick(app);
    });
}

fn close_window(e: &E2e, name: &str) -> E2eResult {
    if let Some(window) = e.app(|app| app.editors.window(name)) {
        window.performClose(None);
        ensure!(
            e.wait_until(2.0, |app| !app.editors.has_window(name)),
            "关闭 {name} 的窗口后应从表中移除"
        );
    }
    Ok(())
}

fn cleanup(e: &E2e) {
    for name in [TEXT_CARD, IMAGE_CARD] {
        let _ = close_window(e, name);
    }
    e.app(actions::hide_shelf);
    e.resume_clock();
    let _ = e.clear_files();
    settle_inactive(e);
}
