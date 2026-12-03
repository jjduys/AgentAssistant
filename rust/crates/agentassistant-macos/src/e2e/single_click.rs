//! e2e 场景·单击吊栏卡片即打开（任务单 11，用户故事 75）。
//!
//! 与用户使用时相同的条件：吊栏经触发角真实展开（非激活面板、本应用不在前台、触发与收起采样照常运行），
//! 向卡片中点投递一次合成的真实鼠标单击——在本进程内构造 `NSEvent`（按下、抬起各一个，
//! windowNumber 为吊栏面板），放进本应用事件队列，由事件循环取出后经 `NSApplication sendEvent:` 分发；
//! 不直接调用卡片的处理函数，也不做任何系统级事件注入。断言一次单击即打开对应文档（文字卡片与图片卡片各一次）。
//!
//! 环境降级：屏幕锁定或吊栏面板无法展开时，窗口服务器不会按真实方式投递点击，场景打印“未验证”并跳过，
//! 不算通过（见 `VALIDATION.md`）。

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
        println!("e2e: 单击打开卡片 未验证：屏幕已锁定，窗口服务器不投递点击（不计为通过）");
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
    // 卡片中部（文字卡片是摘录标签、图片卡片是缩略图）与底部文件名标签各单击一次。
    for (name, spot) in [
        (TEXT_CARD, Spot::Body),
        (IMAGE_CARD, Spot::Body),
        (TEXT_CARD, Spot::NameLabel),
    ] {
        single_click_opens(e, name, spot)?;
    }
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

/// 经触发角真实展开吊栏，对 `name` 的卡片在 `spot` 处单击一次，断言其窗口出现。
fn single_click_opens(e: &E2e, name: &str, spot: Spot) -> E2eResult {
    settle_inactive(e);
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

    let hit = panel
        .contentView()
        // 内容视图铺满窗口、原点为 0：其父视图坐标即窗口坐标。
        .and_then(|content| content.hitTest(in_window))
        .map(|v| v.class().name().to_string_lossy().into_owned())
        .unwrap_or_else(|| "<无>".into());
    println!("e2e: 单击 {name}（{spot:?}）：命中视图 {hit}");

    click_once(e, &panel, in_window);
    let opened = e.wait_until(1.5, |app| app.editors.has_window(name));
    ensure!(
        opened,
        "单击一次吊栏上的 {name} 卡片（{spot:?}）应打开该文档（命中视图 {hit}，吊栏可见={}）",
        e.app(|app| app.shelf.is_visible())
    );
    close_window(e, name)?;
    Ok(())
}

/// 投递一次单击：按下与抬起两个合成 NSEvent 依次放进本应用事件队列，
/// 由 [`E2e::spin`] 取出并经 `NSApplication sendEvent:` 分发（卡片在 mouseDown 里若进入跟踪循环，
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
