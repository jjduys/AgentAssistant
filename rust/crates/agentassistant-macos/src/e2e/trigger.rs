//! e2e 场景·触发角与自动收起（任务单 05）：用注入的鼠标位置序列驱动真实的事件泵采样，
//! 断言吊栏窗口的可见性变化；外部点击与 Esc 通过监视回调使用的同一组处理函数驱动。
//! 不合成任何系统级键鼠事件。

use agentassistant_core::shelf_policy::{Point, Rect, TriggerCorner};
use objc2_app_kit::NSScreen;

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
    e.spin(0.3);
    ensure!(!visible(e), "鼠标在屏幕中部时吊栏应保持收起");
    ensure!(
        e.app(|app| app.trigger.monitors_installed()),
        "外部点击监视应已安装"
    );

    // 菜单栏中部与其他角不触发。
    for (label, spot) in [("菜单栏中部", top_middle), ("右下角", bottom_right)] {
        park(e, spot, false);
        e.spin(0.4);
        ensure!(!visible(e), "{label}不应触发吊栏");
        park(e, center, false);
        e.spin(0.2);
    }

    // 所选角：进入后展开，并贴在屏幕内。
    park(e, top_left, false);
    ensure!(
        e.wait_until(1.0, |app| app.shelf.is_visible()),
        "鼠标进入左上角后吊栏应展开"
    );
    let panel = e.app(|app| app.shelf.panel_frame());
    ensure!(
        main.contains_rect(&panel),
        "吊栏应在屏内，实际 {panel:?} 屏幕 {main:?}"
    );
    ensure!(!e.app_is_active(), "触发展开不应激活本应用");

    // 悬停在吊栏内：保持显示超过 3 秒。
    let inside = Point {
        x: panel.x + panel.width / 2.0,
        y: panel.y + panel.height / 2.0,
    };
    park(e, inside, false);
    e.spin(DISMISS_SECONDS + 0.4);
    ensure!(visible(e), "鼠标悬停在吊栏内时不应自动收起");

    // 离开：2.5 秒内保持，之后收起。
    park(e, center, false);
    e.spin(DISMISS_SECONDS - 0.6);
    ensure!(visible(e), "离开不足 3 秒不应收起");
    ensure!(
        e.wait_until(1.5, |app| !app.shelf.is_visible()),
        "离开 3 秒后吊栏应自动收起"
    );

    // 重新进入取消倒计时：先展开，离开 2 秒，回到吊栏内，再等 3.5 秒仍可见。
    reopen_by_corner(e, center, top_left)?;
    park(e, center, false);
    e.spin(2.0);
    park(e, inside, false);
    e.spin(DISMISS_SECONDS + 0.5);
    ensure!(visible(e), "回到吊栏内应取消倒计时");

    // 拖拽中不收起；在外部结束后重新计时 3 秒。
    e.app(|app| app.assistant.set_dragging(true));
    park(e, center, true);
    e.spin(DISMISS_SECONDS + 0.5);
    ensure!(visible(e), "拖拽进行中不应收起");
    park(e, center, false);
    e.spin(DISMISS_SECONDS - 0.8);
    ensure!(visible(e), "拖拽在外部结束后应重新计时，不应立即收起");
    ensure!(
        e.wait_until(2.0, |app| !app.shelf.is_visible()),
        "拖拽结束 3 秒后应收起"
    );

    // 阻止触发：设置窗口可见、按着鼠标键。
    e.app(|app| app.trigger.set_block(TriggerBlock::Settings, true));
    park(e, top_left, false);
    e.spin(0.4);
    ensure!(!visible(e), "设置窗口可见时触发角不应触发");
    park(e, center, false);
    e.spin(0.2);
    e.app(|app| app.trigger.set_block(TriggerBlock::Settings, false));
    park(e, top_left, true);
    e.spin(0.4);
    ensure!(!visible(e), "按着鼠标键时触发角不应触发");
    park(e, center, false);
    e.spin(0.2);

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
    e.spin(0.3);
    ensure!(visible(e), "吊栏已可见时进入触发角应保持可见");
    e.app(|app| app.shelf.hide());

    e.app(|app| app.trigger.inject_pointer(Some((center, false))));
    e.spin(0.2);
    Ok(())
}

fn visible(e: &E2e) -> bool {
    e.app(|app| app.shelf.is_visible())
}

/// 注入指针状态并让事件泵取到一次采样。
fn park(e: &E2e, point: Point, mouse_down: bool) {
    e.app(|app| app.trigger.inject_pointer(Some((point, mouse_down))));
    e.spin(0.25);
}

/// 先离开再进入触发角，等吊栏展开。
fn reopen_by_corner(e: &E2e, away: Point, corner: Point) -> E2eResult {
    park(e, away, false);
    park(e, corner, false);
    ensure!(
        e.wait_until(1.0, |app| app.shelf.is_visible()),
        "进入触发角后吊栏应展开"
    );
    Ok(())
}
