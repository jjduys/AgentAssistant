//! 触发角采样、自动收起与外部点击监视（任务单 05）。
//!
//! 职责：
//! - 每个事件泵周期（100 毫秒，[`tick`] 挂在 `runloop::TICK_HOOKS`）取出“事实”（鼠标位置、各屏 frame、
//!   吊栏窗口位置、鼠标键状态、是否被阻止），交给核心 `Assistant::sample_pointer` 判定，
//!   按结果展开（贴在触发角所在屏幕）或收起吊栏；
//! - 安装 NSEvent 全局/本地鼠标按下监视：点击吊栏以外任何位置收起（不含菜单栏图标与“＋”菜单弹出期间）；
//!   吊栏内按 Esc 收起；
//! - 给其他功能留的接口：03 在“＋”菜单弹出前后调用 `app.trigger.set_block(TriggerBlock::AddMenu, ..)`；
//!   08/10 在设置/关于窗口显示、关闭时调用 `set_block(TriggerBlock::Settings / About, ..)`；
//!   03/04 在拖入、拖出开始与结束时调用 `app.assistant.set_dragging(..)`。
//!
//! e2e 注入：`inject_pointer` 用给定的指针位置序列取代真实鼠标，不合成任何系统级事件。
//! 注入期间监视回调忽略真实键鼠事件（主人同时在用电脑时，真实点击、按键不得干扰场景），
//! 外部点击与 Esc 由 e2e 直接调用 [`handle_click`] / [`handle_key_down`] 驱动。

use std::cell::Cell;
use std::ptr::NonNull;
use std::rc::Rc;

use agentassistant_core::assistant::{PointerSample, ShelfSignal};
use agentassistant_core::shelf_policy::{Point, Rect};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSApplication, NSEvent, NSEventMask, NSEventType, NSMenuDidBeginTrackingNotification,
    NSMenuDidEndTrackingNotification, NSScreen,
};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSObjectProtocol, NSRect};

use crate::app::{actions, App};
use crate::dialogs;

/// Esc 的键码。
const KEY_ESCAPE: u16 = 53;

/// 吊栏以外会阻止触发角展开（或暂停自动收起）的外壳状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerBlock {
    /// 设置窗口可见：阻止触发角展开。
    Settings,
    /// 关于窗口显示中：阻止触发角展开。
    About,
    /// 吊栏右侧“＋”菜单弹出期间：暂停自动收起，且点击不触发外部点击收起。
    AddMenu,
}

/// 点击事件落在哪里（决定是否算“吊栏以外”）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClickTarget {
    /// 吊栏窗口内。
    ShelfWindow,
    /// 菜单栏图标。
    StatusItem,
    /// 其他位置（其他窗口、其他应用）。
    Other,
}

/// e2e 注入的鼠标状态。
#[derive(Debug, Clone, Copy)]
struct InjectedPointer {
    point: Point,
    mouse_down: bool,
}

/// NSEvent 监视句柄；析构时移除。
struct Monitors {
    handles: Vec<Retained<AnyObject>>,
}

impl Drop for Monitors {
    fn drop(&mut self) {
        for handle in &self.handles {
            // SAFETY: 句柄由 addGlobal/LocalMonitor 返回，类型正确，且只移除一次。
            unsafe { NSEvent::removeMonitor(handle) };
        }
    }
}

/// 状态栏右键菜单是否打开：监听 AppKit 的菜单开始/结束跟踪通知（对应原版 `statusItem.menu == nil`）。
///
/// muda 已占用 NSMenu 的 delegate，不能再挂 `menuWillOpen`/`menuDidClose`，所以改用通知；
/// 只认当前右键菜单的 NSMenu（其他菜单如文本框右键菜单不算）。
#[derive(Default)]
struct StatusMenuWatch {
    open: Rc<Cell<bool>>,
    /// 当前右键菜单的 NSMenu 地址（`App::refresh_menu` 每次重建后更新）。
    current: Rc<Cell<usize>>,
    /// 本次打开时被跟踪的 NSMenu 地址（菜单打开期间即便被替换，也认得出它的结束通知）。
    tracked: Rc<Cell<usize>>,
    observers: Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
}

impl StatusMenuWatch {
    fn install(&mut self) {
        if !self.observers.is_empty() {
            return;
        }
        let center = NSNotificationCenter::defaultCenter();
        let object_addr = |note: NonNull<NSNotification>| -> usize {
            // SAFETY: 通知回调期间 note 指针有效。
            unsafe { note.as_ref() }
                .object()
                .map_or(0, |o| Retained::as_ptr(&o) as usize)
        };
        let (open, current, tracked) = (
            self.open.clone(),
            self.current.clone(),
            self.tracked.clone(),
        );
        let begin = RcBlock::new(move |note: NonNull<NSNotification>| {
            let addr = object_addr(note);
            if addr != 0 && addr == current.get() {
                tracked.set(addr);
                open.set(true);
            }
        });
        let (open, tracked) = (self.open.clone(), self.tracked.clone());
        let end = RcBlock::new(move |note: NonNull<NSNotification>| {
            if open.get() && object_addr(note) == tracked.get() {
                open.set(false);
            }
        });
        // SAFETY: 通知名是 AppKit 导出常量；block 只改主线程内的共享标志。
        unsafe {
            for (name, block) in [
                (NSMenuDidBeginTrackingNotification, &begin),
                (NSMenuDidEndTrackingNotification, &end),
            ] {
                self.observers
                    .push(center.addObserverForName_object_queue_usingBlock(
                        Some(name),
                        None,
                        None,
                        block,
                    ));
            }
        }
    }
}

impl Drop for StatusMenuWatch {
    fn drop(&mut self) {
        let center = NSNotificationCenter::defaultCenter();
        for observer in &self.observers {
            // SAFETY: observer 由同一个通知中心的 addObserverForName 返回，只注销一次。
            unsafe { center.removeObserver(observer.as_ref()) };
        }
    }
}

/// 触发角采样、自动收起与外部点击监视的外壳状态。
#[derive(Default)]
pub struct TriggerWatch {
    status_menu: StatusMenuWatch,
    settings_visible: bool,
    about_visible: bool,
    add_menu_open: bool,
    injected: Option<InjectedPointer>,
    /// 注入的屏幕几何（e2e 用，任务单 17）：`Some` 时取代真实屏幕列表，每块屏幕的可见区即其 frame。
    injected_screens: Option<Vec<Rect>>,
    monitors: Option<Monitors>,
}

impl TriggerWatch {
    /// 设置或清除一种阻止状态。
    pub fn set_block(&mut self, block: TriggerBlock, on: bool) {
        match block {
            TriggerBlock::Settings => self.settings_visible = on,
            TriggerBlock::About => self.about_visible = on,
            TriggerBlock::AddMenu => self.add_menu_open = on,
        }
    }

    /// 登记当前右键菜单的 NSMenu（每次重建菜单后调用），并确保菜单开合通知已订阅。
    pub fn track_status_menu(&mut self, menu: &crate::menu::ContextMenu) {
        self.status_menu.install();
        let ns_menu = menu.ns_menu();
        self.status_menu
            .current
            .set(Retained::as_ptr(&ns_menu) as usize);
    }

    /// 状态栏右键菜单是否正打开着。
    pub fn status_menu_open(&self) -> bool {
        self.status_menu.open.get()
    }

    /// 注入鼠标状态（e2e 用）：`Some((位置, 是否按着鼠标键))` 取代真实鼠标，`None` 恢复真实鼠标。
    pub fn inject_pointer(&mut self, state: Option<(Point, bool)>) {
        self.injected = state.map(|(point, mouse_down)| InjectedPointer { point, mouse_down });
    }

    /// 注入屏幕几何（e2e 用）：`Some(各屏 frame)` 取代真实屏幕（可见区取 frame 本身），`None` 恢复真实屏幕。
    /// 用来在单显示器环境里证明吊栏按实际展开所在的屏幕布局。
    pub fn inject_screens(&mut self, screens: Option<Vec<Rect>>) {
        self.injected_screens = screens;
    }

    /// 是否处于注入状态：此时真实鼠标位置与监视到的真实键鼠事件都不参与判定。
    fn injecting(&self) -> bool {
        self.injected.is_some()
    }

    /// 是否已安装外部点击监视（e2e 断言用）。
    pub fn monitors_installed(&self) -> bool {
        self.monitors.is_some()
    }

    /// 首次采样时安装全局与本地鼠标监视（幂等）。
    fn ensure_monitors(&mut self, mtm: MainThreadMarker) {
        if self.monitors.is_some() {
            return;
        }
        let mouse =
            NSEventMask::LeftMouseDown | NSEventMask::RightMouseDown | NSEventMask::OtherMouseDown;
        let mut handles = Vec::new();

        // 全局监视：其他应用里的点击一定在吊栏以外。
        let global = RcBlock::new(move |_event: NonNull<NSEvent>| {
            crate::app::with_app(|app| {
                if !app.trigger.injecting() {
                    handle_click(app, ClickTarget::Other);
                }
            });
        });
        if let Some(handle) = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(mouse, &global)
        {
            handles.push(handle);
        }

        // 本地监视：本应用内的点击与按键，先判定落点再放行事件。
        let local = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
            // SAFETY: AppKit 保证回调期间 event 指针有效。
            let ev = unsafe { event.as_ref() };
            let target = click_target(mtm, ev);
            let consumed = crate::app::with_app(|app| {
                if app.trigger.injecting() {
                    return false;
                }
                match ev.r#type() {
                    NSEventType::KeyDown => {
                        handle_key_down(app, ev.keyCode(), target == ClickTarget::ShelfWindow)
                    }
                    _ => {
                        handle_click(app, target);
                        false
                    }
                }
            })
            .unwrap_or(false);
            if ev.r#type() == NSEventType::KeyDown {
                crate::input_trace::trace("monitor.keyDown", || {
                    format!(
                        "code={} target={target:?} consumed={consumed}",
                        ev.keyCode()
                    )
                });
            }
            if consumed {
                std::ptr::null_mut()
            } else {
                event.as_ptr()
            }
        });
        let local_mask = mouse | NSEventMask::KeyDown;
        // SAFETY: 回调返回原事件指针或空指针，均合法。
        if let Some(handle) =
            unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(local_mask, &local) }
        {
            handles.push(handle);
        }
        self.monitors = Some(Monitors { handles });
    }
}

/// 判断事件落点：吊栏窗口、菜单栏图标（状态栏窗口）或其他。
fn click_target(mtm: MainThreadMarker, event: &NSEvent) -> ClickTarget {
    let Some(window) = event.window(mtm) else {
        return ClickTarget::Other;
    };
    if window.downcast_ref::<crate::shelf::ShelfPanel>().is_some() {
        return ClickTarget::ShelfWindow;
    }
    let object: &AnyObject = &window;
    if object
        .class()
        .name()
        .to_string_lossy()
        .contains("StatusBar")
    {
        return ClickTarget::StatusItem;
    }
    ClickTarget::Other
}

/// 鼠标按下：吊栏可见、不在“＋”菜单期间、落点在吊栏与菜单栏图标之外 → 收起。
/// 输入：落点分类。供监视回调与 e2e 直接调用。
pub fn handle_click(app: &mut App, target: ClickTarget) {
    if app.shelf.is_visible() && !app.trigger.add_menu_open && target == ClickTarget::Other {
        actions::hide_shelf(app);
    }
}

/// 按键：吊栏内按 Esc 收起并吞掉该事件。输出：事件是否已被消费。
pub fn handle_key_down(app: &mut App, key_code: u16, in_shelf_window: bool) -> bool {
    if in_shelf_window && key_code == KEY_ESCAPE && app.shelf.is_visible() {
        actions::hide_shelf(app);
        return true;
    }
    false
}

/// 各屏幕的完整 frame 与可见区（核心坐标），按系统屏幕顺序；有注入的屏幕几何时用注入值。
fn screens(app: &App) -> Vec<(Rect, Rect)> {
    if let Some(injected) = &app.trigger.injected_screens {
        return injected.iter().map(|r| (*r, *r)).collect();
    }
    NSScreen::screens(app.mtm)
        .iter()
        .map(|s| (core_rect(s.frame()), core_rect(s.visibleFrame())))
        .collect()
}

fn core_rect(r: NSRect) -> Rect {
    Rect {
        x: r.origin.x,
        y: r.origin.y,
        width: r.size.width,
        height: r.size.height,
    }
}

/// 事件泵钩子：采样一次，按核心给出的信号展开或收起吊栏。
pub fn tick(app: &mut App) {
    app.trigger.ensure_monitors(app.mtm);

    let (pointer, mouse_down) = match app.trigger.injected {
        Some(injected) => (injected.point, injected.mouse_down),
        None => {
            let mouse = NSEvent::mouseLocation();
            (
                Point {
                    x: mouse.x,
                    y: mouse.y,
                },
                NSEvent::pressedMouseButtons() != 0,
            )
        }
    };
    let screens = screens(app);
    let modal = NSApplication::sharedApplication(app.mtm)
        .modalWindow()
        .is_some();
    let sample = PointerSample {
        pointer,
        screens: screens.iter().map(|(frame, _)| *frame).collect(),
        shelf_frame: app.shelf.is_visible().then(|| app.shelf.panel_frame()),
        mouse_down,
        trigger_blocked: modal
            || app.trigger.settings_visible
            || app.trigger.about_visible
            || app.trigger.status_menu_open(),
        dismissal_paused: app.trigger.add_menu_open,
    };
    match app.assistant.sample_pointer(&sample) {
        ShelfSignal::None => {}
        ShelfSignal::Show { screen } => show_on_screen(app, screen),
        ShelfSignal::Hide => actions::hide_shelf(app),
    }
}

/// 在第 `index` 个屏幕上展开吊栏（贴该屏幕可见区的触发角一侧）；读取失败时提示错误。
fn show_on_screen(app: &mut App, index: usize) {
    let Some((_, visible)) = screens(app).get(index).copied() else {
        return;
    };
    match app.assistant.shelf_view() {
        Ok(view) => {
            let frame = app.assistant.shelf_frame(visible);
            actions::present_shelf(app, frame, &view);
        }
        Err(error) => dialogs::show_error(app.mtm, &error.to_string()),
    }
}

#[cfg(feature = "e2e")]
/// e2e 启动时把注入指针停在主屏中央，避免真实鼠标恰好停在触发角而干扰其他场景。
pub fn park_pointer_for_e2e(app: &mut App) {
    let frame = NSScreen::mainScreen(app.mtm)
        .map(|s| core_rect(s.frame()))
        .unwrap_or(Rect {
            x: 0.0,
            y: 0.0,
            width: 1280.0,
            height: 800.0,
        });
    let center = Point {
        x: frame.x + frame.width / 2.0,
        y: frame.y + frame.height / 2.0,
    };
    app.trigger.inject_pointer(Some((center, false)));
}
