//! e2e 场景·触发角与自动收起（任务单 05）：用注入的鼠标位置序列驱动采样，断言吊栏窗口的可见性变化；
//! 外部点击与 Esc 通过监视回调使用的同一组处理函数驱动。不合成任何系统级键鼠事件。
//!
//! 确定性：场景开始时冻结受控时钟，3 秒倒计时靠 `advance_clock` 推进而非真实等待；每步注入后
//! 直接调用事件泵钩子 `trigger::tick` 采样一次（定时器期间照常触发，同一指针与时刻下重复采样结果不变）。
//! 只有第一次进入触发角走真实定时器，验证钩子已挂到事件泵。

use agentassistant_core::shelf_policy::{Point, Rect, TriggerCorner};
use objc2::runtime::ProtocolObject;
use objc2::{msg_send, Message};
use objc2_app_kit::{
    NSDraggingInfo, NSMenuDidBeginTrackingNotification, NSMenuDidEndTrackingNotification, NSScreen,
};
use objc2_foundation::NSNotificationCenter;

use super::{ensure, E2e, E2eResult};
use crate::app::actions;
use crate::trigger::{self, ClickTarget, TriggerBlock};

/// 自动收起等待时长（秒），与核心常量一致。
const DISMISS_SECONDS: f64 = 3.0;

pub fn run(e: &mut E2e) -> E2eResult {
    let screens = e.app(|app| {
        NSScreen::screens(app.mtm)
            .iter()
            .map(|s| {
                let f = s.frame();
                Rect {
                    x: f.origin.x,
                    y: f.origin.y,
                    width: f.size.width,
                    height: f.size.height,
                }
            })
            .collect::<Vec<_>>()
    });
    ensure!(!screens.is_empty(), "没有可用屏幕");
    let main = screens[0];
    e.freeze_clock();
    e.app(|app| app.assistant.set_trigger_corner(TriggerCorner::TopLeft));
    e.app(|app| app.shelf.hide());

    let center = Point {
        x: main.x + main.width / 2.0,
        y: main.y + main.height / 2.0,
    };
    let top_left = Point {
        x: main.x + 5.0,
        y: main.y + main.height - 5.0,
    };
    let top_middle = Point {
        x: main.x + main.width / 2.0,
        y: main.y + main.height - 5.0,
    };
    let bottom_right = Point {
        x: main.x + main.width - 5.0,
        y: main.y + 5.0,
    };

    park(e, center, false);
    ensure!(!visible(e), "鼠标在屏幕中部时吊栏应保持收起");
    ensure!(
        e.app(|app| app.trigger.monitors_installed()),
        "外部点击监视应已安装"
    );

    // 菜单栏中部与其他角不触发。
    for (label, spot) in [("菜单栏中部", top_middle), ("右下角", bottom_right)] {
        park(e, spot, false);
        ensure!(!visible(e), "{label}不应触发吊栏");
        park(e, center, false);
    }

    // 所选角：进入后展开（由事件泵定时器采样），并贴在屏幕内。
    let mark = e.activation_mark();
    e.app(|app| app.trigger.inject_pointer(Some((top_left, false))));
    ensure!(
        e.wait_until(5.0, |app| app.shelf.is_visible()),
        "鼠标进入左上角后吊栏应展开（事件泵应在采样）"
    );
    let panel = e.app(|app| app.shelf.panel_frame());
    ensure!(
        main.contains_rect(&panel),
        "吊栏应在屏内，实际 {panel:?} 屏幕 {main:?}"
    );
    ensure!(!e.activated_since(mark), "触发展开不应激活本应用");

    // 悬停在吊栏内：保持显示超过 3 秒。
    let inside = Point {
        x: panel.x + panel.width / 2.0,
        y: panel.y + panel.height / 2.0,
    };
    park(e, inside, false);
    wait_and_sample(e, inside, false, DISMISS_SECONDS + 0.5);
    ensure!(visible(e), "鼠标悬停在吊栏内时不应自动收起");

    // 离开：2.9 秒保持，满 3 秒收起。
    park(e, center, false);
    wait_and_sample(e, center, false, DISMISS_SECONDS - 0.1);
    ensure!(visible(e), "离开不足 3 秒不应收起");
    wait_and_sample(e, center, false, 0.1);
    ensure!(!visible(e), "离开 3 秒后吊栏应自动收起");

    // 重新进入取消倒计时：先展开，离开 2 秒，回到吊栏内，再过 3.5 秒仍可见。
    reopen_by_corner(e, center, top_left)?;
    park(e, center, false);
    wait_and_sample(e, center, false, 2.0);
    park(e, inside, false);
    wait_and_sample(e, inside, false, DISMISS_SECONDS + 0.5);
    ensure!(visible(e), "回到吊栏内应取消倒计时");

    // 拖拽中不收起；在外部结束后重新计时 3 秒。
    e.app(|app| app.assistant.set_dragging(true));
    park(e, center, true);
    wait_and_sample(e, center, true, DISMISS_SECONDS + 0.5);
    ensure!(visible(e), "拖拽进行中不应收起");
    park(e, center, false);
    wait_and_sample(e, center, false, DISMISS_SECONDS - 0.1);
    ensure!(visible(e), "拖拽在外部结束后应重新计时，不应立即收起");
    wait_and_sample(e, center, false, 0.1);
    ensure!(!visible(e), "拖拽结束 3 秒后应收起");

    // 阻止触发：设置窗口可见、按着鼠标键。
    e.app(|app| app.trigger.set_block(TriggerBlock::Settings, true));
    park(e, top_left, false);
    ensure!(!visible(e), "设置窗口可见时触发角不应触发");
    park(e, center, false);
    e.app(|app| app.trigger.set_block(TriggerBlock::Settings, false));
    park(e, top_left, true);
    ensure!(!visible(e), "按着鼠标键时触发角不应触发");
    park(e, center, false);

    // 外部点击与 Esc。
    reopen_by_corner(e, center, top_left)?;
    park(e, inside, false);
    for (label, target) in [
        ("吊栏内点击", ClickTarget::ShelfWindow),
        ("菜单栏图标点击", ClickTarget::StatusItem),
    ] {
        e.app(|app| trigger::handle_click(app, target));
        ensure!(visible(e), "{label}不应收起吊栏");
    }
    e.app(|app| app.trigger.set_block(TriggerBlock::AddMenu, true));
    e.app(|app| trigger::handle_click(app, ClickTarget::Other));
    ensure!(visible(e), "“＋”菜单弹出期间点击不应收起吊栏");
    e.app(|app| app.trigger.set_block(TriggerBlock::AddMenu, false));
    e.app(|app| trigger::handle_click(app, ClickTarget::Other));
    ensure!(!visible(e), "点击吊栏以外的位置应收起吊栏");

    reopen_by_corner(e, center, top_left)?;
    park(e, inside, false);
    let consumed = e.app(|app| trigger::handle_key_down(app, 53, false));
    ensure!(!consumed && visible(e), "吊栏外的 Esc 不应收起吊栏");
    let consumed = e.app(|app| trigger::handle_key_down(app, 36, true));
    ensure!(!consumed && visible(e), "吊栏内的非 Esc 按键不应收起吊栏");
    let consumed = e.app(|app| trigger::handle_key_down(app, 53, true));
    ensure!(consumed && !visible(e), "吊栏内按 Esc 应收起并消费该事件");

    // 已可见时进入触发角不重复展开（也不重置）：用快捷键展开后进入触发角仍只有一个可见吊栏。
    e.app(actions::show_shelf);
    park(e, top_left, false);
    ensure!(visible(e), "吊栏已可见时进入触发角应保持可见");
    e.app(|app| app.shelf.hide());

    park(e, center, false);
    e.resume_clock();
    Ok(())
}

fn visible(e: &E2e) -> bool {
    e.app(|app| app.shelf.is_visible())
}

/// 注入指针状态并立即采样一次（与事件泵定时器调用同一个钩子）。
fn park(e: &E2e, point: Point, mouse_down: bool) {
    e.app(|app| {
        app.trigger.inject_pointer(Some((point, mouse_down)));
        trigger::tick(app);
    });
}

/// 指针停在原处，受控时钟推进 `seconds` 秒后再采样一次。
fn wait_and_sample(e: &E2e, point: Point, mouse_down: bool, seconds: f64) {
    e.advance_clock(seconds);
    park(e, point, mouse_down);
}

/// 先离开再进入触发角，吊栏应随即展开。
fn reopen_by_corner(e: &E2e, away: Point, corner: Point) -> E2eResult {
    park(e, away, false);
    park(e, corner, false);
    ensure!(visible(e), "进入触发角后吊栏应展开");
    Ok(())
}

/// 向吊栏画布发拖放目的地回调（与 AppKit 发的同名消息一致；sender 为空）。
fn canvas_drag_callback(e: &E2e, which: DragCallback) {
    // 回调内部会 with_app，所以必须在借用 App 之外发送。
    let canvas = e.app(|app| app.shelf.canvas().retain());
    let none: Option<&ProtocolObject<dyn NSDraggingInfo>> = None;
    // SAFETY: 画布实现了这些拖放回调，参数类型与 NSDraggingDestination 声明一致。
    unsafe {
        match which {
            DragCallback::Exited => {
                let _: () = msg_send![&*canvas, draggingExited: none];
            }
            DragCallback::Concluded => {
                let _: () = msg_send![&*canvas, concludeDragOperation: none];
            }
        }
    }
}

#[derive(Clone, Copy)]
enum DragCallback {
    Exited,
    Concluded,
}

/// 拖入时指针离开吊栏不清“拖拽中”（原版 `Shelf.swift:204` 的 draggingExited 不回调 onDragChanged）：
/// 鼠标键仍按着、指针在吊栏外超过 3 秒，吊栏不得收起；放下（concludeDragOperation）之后才恢复自动收起。
pub fn run_drag_exit(e: &mut E2e) -> E2eResult {
    let (center, top_left) = e.app(|app| {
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
    e.freeze_clock();
    e.app(|app| app.assistant.set_trigger_corner(TriggerCorner::TopLeft));
    e.app(|app| app.shelf.hide());
    park(e, center, false);
    reopen_by_corner(e, center, top_left)?;
    park(e, center, true);

    // 拖入吊栏（draggingEntered 的效果），随后指针离开：吊栏不收起。
    e.app(|app| app.assistant.set_dragging(true));
    canvas_drag_callback(e, DragCallback::Exited);
    park(e, center, true);
    wait_and_sample(e, center, true, DISMISS_SECONDS + 0.5);
    ensure!(
        visible(e),
        "拖入后指针离开吊栏（draggingExited）不应清除拖拽状态，吊栏不应在拖拽中途收起"
    );

    // 在吊栏外放下：拖拽结束，重新计时 3 秒后收起。
    canvas_drag_callback(e, DragCallback::Concluded);
    park(e, center, true);
    wait_and_sample(e, center, true, DISMISS_SECONDS - 0.1);
    ensure!(visible(e), "拖拽结束后应重新计时，不应立即收起");
    wait_and_sample(e, center, true, 0.2);
    ensure!(!visible(e), "拖拽结束 3 秒后吊栏应收起");

    park(e, center, false);
    e.resume_clock();
    Ok(())
}

/// 发出右键菜单（状态栏菜单）开始/结束跟踪的真实 AppKit 通知（object 为当前菜单的 NSMenu）。
fn post_menu_tracking(e: &E2e, begin: bool) {
    let menu = e.app(|app| app.menu.ns_menu());
    // SAFETY: 通知名是 AppKit 导出的常量；在主线程发送，观察者只改共享标志。
    unsafe {
        let name = if begin {
            NSMenuDidBeginTrackingNotification
        } else {
            NSMenuDidEndTrackingNotification
        };
        NSNotificationCenter::defaultCenter().postNotificationName_object(name, Some(&menu));
    }
}

/// 右键菜单打开期间触发角不展开吊栏（原版 `App.swift:120` 要求 `statusItem.menu == nil`）；菜单关闭后恢复。
pub fn run_status_menu_open(e: &mut E2e) -> E2eResult {
    let (center, top_left) = e.app(|app| {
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
    e.freeze_clock();
    e.app(|app| app.assistant.set_trigger_corner(TriggerCorner::TopLeft));
    e.app(|app| app.shelf.hide());
    park(e, center, false);

    post_menu_tracking(e, true);
    park(e, top_left, false);
    ensure!(!visible(e), "右键菜单打开期间进入触发角不应展开吊栏");
    park(e, center, false);

    post_menu_tracking(e, false);
    reopen_by_corner(e, center, top_left)?;
    e.app(|app| app.shelf.hide());
    park(e, center, false);
    e.resume_clock();
    Ok(())
}
