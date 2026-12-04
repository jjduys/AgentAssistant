//! 菜单栏图标（tray-icon）：模板图标；左键切换吊栏；右键先收起吊栏、按当前状态重建菜单，再由
//! tray-icon 弹出菜单。
//!
//! 托盘事件走 `TrayIconEvent::set_event_handler` 同步回调：tray-icon 在 `rightMouseDown:` 里先发事件、
//! 后弹菜单，因此回调里重建的菜单就是本次弹出的菜单。回调重入（App 正被占用）时事件先排队，
//! 由 `runloop` 的事件泵兜底处理。

use std::cell::RefCell;
use std::collections::VecDeque;

use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::app::{actions, with_app, App};
use crate::menu::ContextMenu;

/// 菜单栏图标边长（点）。
const ICON_SIZE: u32 = 22;
/// 创建时的初始悬停提示（沿用原版 `BrandIcon.swift` 的描述）；装配完成后由 `App::refresh_menu` 换成带快捷键的完整提示。
const TOOLTIP: &str = "AgentAssistant 智能体助手";

/// 菜单栏图标句柄；析构时从菜单栏移除。
pub struct Tray {
    icon: TrayIcon,
}

impl Tray {
    /// 创建菜单栏图标（模板图、左键不弹菜单）。输出：句柄或中文失败原因。
    pub fn new() -> Result<Self, String> {
        let icon = TrayIconBuilder::new()
            .with_icon_templated(template_icon())
            .with_menu_on_left_click(false)
            .with_tooltip(TOOLTIP)
            .build()
            .map_err(|e| format!("无法创建菜单栏图标：{e}"))?;
        Ok(Self { icon })
    }

    /// 更新悬停提示。
    pub fn set_tooltip(&self, tooltip: &str) {
        let _ = self.icon.set_tooltip(Some(tooltip));
    }

    /// 替换右键菜单。
    pub fn set_menu(&self, menu: &ContextMenu) {
        self.icon.set_menu(Some(Box::new(menu.menu.clone())));
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        TrayIconEvent::set_event_handler(None::<fn(TrayIconEvent)>);
    }
}

thread_local! {
    static PENDING: RefCell<VecDeque<TrayIconEvent>> = const { RefCell::new(VecDeque::new()) };
}

/// 接上托盘同步回调。回调由 AppKit 在主线程调用。
pub fn install_event_handler() {
    TrayIconEvent::set_event_handler(Some(|event: TrayIconEvent| {
        PENDING.with(|queue| queue.borrow_mut().push_back(event));
        with_app(pump_events);
    }));
}

/// 处理排队的托盘事件（同步回调与事件泵共用）。
pub fn pump_events(app: &mut App) {
    while let Some(event) = PENDING.with(|queue| queue.borrow_mut().pop_front()) {
        handle(app, event);
    }
}

fn handle(app: &mut App, event: TrayIconEvent) {
    if let TrayIconEvent::Click {
        button,
        button_state,
        ..
    } = event
    {
        match (button, button_state) {
            (MouseButton::Left, MouseButtonState::Up) => actions::toggle_shelf(app),
            (MouseButton::Right, MouseButtonState::Down) => {
                actions::hide_shelf(app);
                app.refresh_menu();
            }
            _ => {}
        }
    }
}

#[cfg(feature = "e2e")]
/// e2e 专用触发入口：以一次菜单栏图标左键抬起事件调用托盘事件的同一处理函数（[`handle`]），
/// 不合成真实鼠标事件。
pub fn left_click_for_e2e(app: &mut App) {
    handle(
        app,
        TrayIconEvent::Click {
            id: tray_icon::TrayIconId::new("e2e"),
            position: tray_icon::dpi::PhysicalPosition::new(0.0, 0.0),
            rect: tray_icon::Rect::default(),
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
        },
    );
}

/// 模板图：一根横杆下挂两张卡片（只用 alpha，系统按明暗模式着色）。
fn template_icon() -> Icon {
    let size = ICON_SIZE;
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let bar = (4..=5).contains(&y) && (2..=19).contains(&x);
            let left_card = (8..=16).contains(&y) && (4..=9).contains(&x);
            let right_card = (8..=13).contains(&y) && (12..=18).contains(&x);
            let strings = (6..=7).contains(&y) && (x == 6 || x == 15);
            let alpha = if bar || left_card || right_card || strings {
                255
            } else {
                0
            };
            rgba.extend_from_slice(&[0, 0, 0, alpha]);
        }
    }
    Icon::from_rgba(rgba, size, size).expect("模板图标尺寸固定，必然合法")
}
