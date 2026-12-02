//! 一次性原型：Ferrokit 为主 + objc2 / global-hotkey 补丁。
use std::cell::RefCell;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ferrokit::*;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::*;
use objc2_foundation::{NSObject, NSObjectProtocol, NSPoint, NSString};

const W: f64 = 600.0;
const H: f64 = 120.0;

thread_local! {
    static PANEL: RefCell<Option<WindowRef>> = const { RefCell::new(None) };
    static ITEM: RefCell<Option<Retained<NSStatusItem>>> = const { RefCell::new(None) };
    static HANDLER: RefCell<Option<Retained<Handler>>> = const { RefCell::new(None) };
    static PREV: RefCell<Option<Retained<NSRunningApplication>>> = const { RefCell::new(None) };
    static HOTKEY: RefCell<Option<GlobalHotKeyManager>> = const { RefCell::new(None) };
}

fn demo_file() -> PathBuf {
    let tmp = std::env::var("TMPDIR").unwrap_or_else(|_| "/tmp".into());
    PathBuf::from(tmp).join("proto-shelf-demo.md")
}

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// 采集状态，打印一行 JSON 并覆盖写入 out/state.json。
fn emit(event: &str) {
    let mtm = MainThreadMarker::new().unwrap();
    let (visible, level, hides, cb) = PANEL.with_borrow(|p| match p {
        Some(w) => (w.ns().isVisible(), w.ns().level(), w.ns().hidesOnDeactivate(), w.ns().collectionBehavior().0),
        None => (false, 0, true, 0),
    });
    let active = NSApplication::sharedApplication(mtm).isActive();
    let front = NSWorkspace::sharedWorkspace()
        .frontmostApplication()
        .and_then(|a| a.bundleIdentifier())
        .map(|s| s.to_string())
        .unwrap_or_default();
    let ts = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let json = format!(
        "{{\"event\":\"{}\",\"panel_visible\":{},\"app_is_active\":{},\"frontmost_bundle_id\":\"{}\",\"panel_level\":{},\"hides_on_deactivate\":{},\"collection_behavior\":{},\"ts\":{}}}",
        esc(event), visible, active, esc(&front), level, hides, cb, ts
    );
    println!("{json}");
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("out");
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join("state.json"), json);
}

/// 切换吊栏（快捷键 / 菜单 / 状态栏左键 / 自检共用）。
fn toggle(event: &str) {
    PANEL.with_borrow(|p| {
        if let Some(w) = p {
            let ns = w.ns();
            if ns.isVisible() {
                ns.orderOut(None);
            } else {
                // 补丁：不激活本应用地显示
                ns.orderFrontRegardless();
            }
        }
    });
    emit(event);
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ProtoHandler"]
    struct Handler;

    unsafe impl NSObjectProtocol for Handler {}

    impl Handler {
        #[unsafe(method(statusClick:))]
        fn status_click(&self, _sender: Option<&AnyObject>) {
            let mtm = MainThreadMarker::new().unwrap();
            let right = NSApplication::sharedApplication(mtm)
                .currentEvent()
                .is_some_and(|e| e.r#type() == NSEventType::RightMouseUp);
            if right {
                self.popup(mtm);
            } else {
                toggle("status_left_click");
            }
        }
        #[unsafe(method(menuToggle:))]
        fn menu_toggle(&self, _s: Option<&AnyObject>) {
            toggle("menu_toggle");
        }
        #[unsafe(method(menuQuit:))]
        fn menu_quit(&self, _s: Option<&AnyObject>) {
            emit("menu_quit");
            quit();
        }
    }
);

impl Handler {
    fn popup(&self, mtm: MainThreadMarker) {
        let menu = NSMenu::new(mtm);
        for (title, action) in [("切换吊栏", sel!(menuToggle:)), ("退出", sel!(menuQuit:))] {
            let it = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(mtm.alloc(), &NSString::from_str(title), Some(action), &NSString::new())
            };
            unsafe { it.setTarget(Some(self)) };
            menu.addItem(&it);
        }
        ITEM.with_borrow(|i| {
            if let Some(item) = i {
                // 经典做法：临时挂菜单并模拟点击，弹出后摘掉以保持左键语义
                item.setMenu(Some(&menu));
                if let Some(b) = item.button(mtm) {
                    unsafe { b.performClick(None) };
                }
                item.setMenu(None);
            }
        });
    }
}

/// 补丁（Ferrokit 没有）：NSStatusItem 区分左右键。
fn install_status_item(mtm: MainThreadMarker) {
    let handler: Retained<Handler> = unsafe { msg_send![super(Handler::alloc(mtm).set_ivars(())), init] };
    let item = NSStatusBar::systemStatusBar().statusItemWithLength(-1.0);
    if let Some(b) = item.button(mtm) {
        b.setTitle(&NSString::from_str("▭"));
        unsafe {
            b.setTarget(Some(&handler));
            b.setAction(Some(sel!(statusClick:)));
        }
        b.sendActionOn(NSEventMask::LeftMouseUp | NSEventMask::RightMouseUp);
    }
    ITEM.with_borrow_mut(|i| *i = Some(item));
    HANDLER.with_borrow_mut(|h| *h = Some(handler));
}

/// 补丁（Ferrokit 的 Window::panel 失活即隐藏、会激活）：改写底层 NSPanel。
fn patch_panel(mtm: MainThreadMarker) {
    let Some(w) = windows().into_iter().next() else { return };
    let ns = w.ns();
    ns.setStyleMask(ns.styleMask() | NSWindowStyleMask::NonactivatingPanel | NSWindowStyleMask::Borderless);
    ns.setHidesOnDeactivate(false);
    ns.setLevel(25); // NSStatusWindowLevel
    ns.setCollectionBehavior(NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::FullScreenAuxiliary | NSWindowCollectionBehavior::IgnoresCycle);
    if let Some(screen) = NSScreen::mainScreen(mtm) {
        let f = screen.frame();
        let vf = screen.visibleFrame();
        ns.setFrameOrigin(NSPoint::new(f.origin.x + (f.size.width - W) / 2.0, vf.origin.y + vf.size.height - H - 8.0));
    }
    ns.orderOut(None);
    PANEL.with_borrow_mut(|p| *p = Some(w));
}

fn register_hotkey() {
    let mgr = match GlobalHotKeyManager::new() {
        Ok(m) => m,
        Err(e) => {
            println!("HOTKEY_CONFLICT (manager: {e})");
            return;
        }
    };
    let hk = HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::Space);
    if let Err(e) = mgr.register(hk) {
        println!("HOTKEY_CONFLICT ({e})");
    }
    HOTKEY.with_borrow_mut(|h| *h = Some(mgr));
    let id = hk.id();
    spawn_local(async move {
        loop {
            sleep(Duration::from_millis(40)).await;
            while let Ok(ev) = GlobalHotKeyEvent::receiver().try_recv() {
                if ev.id == id && ev.state == HotKeyState::Pressed {
                    toggle("hotkey");
                }
            }
        }
    })
    .detach();
}

fn main() {
    // 启动前记下原前台应用：Ferrokit 启动时会 activateIgnoringOtherApps，之后还回去。
    PREV.with_borrow_mut(|p| *p = NSWorkspace::sharedWorkspace().frontmostApplication());
    let self_check = std::env::args().any(|a| a == "--self-check") || std::env::var("CHECK").is_ok_and(|v| v == "all");
    let file = demo_file();
    let _ = std::fs::write(&file, "# proto-shelf-demo\n\n拖出测试文件。\n");

    // 吊栏里的卡片：Canvas::draggable 以文件 URL 拖出（Ferrokit 原生）。
    let drag_path = file.clone();
    let card = canvas(move |p| {
        let (w, h) = (p.width(), p.height());
        p.fill_rounded_rect(8.0, 8.0, w - 16.0, h - 16.0, 12.0, Color::rgba(0.15, 0.4, 0.85, 0.9));
        p.bold_text(24.0, 28.0, "proto-shelf-demo.md", 16.0, Color::rgb(1.0, 1.0, 1.0), Align::Start);
        p.text(24.0, 56.0, "拖到访达或其他应用（文件 URL，复制）", 12.0, Color::rgb(1.0, 1.0, 1.0), Align::Start);
    })
    .min_size(W, H)
    .draggable(move || Some(DragItem::File(drag_path.clone())));

    App::new("proto-ferrokit")
        .menu_bar_only()
        .window(Window::new("shelf").size(W, H).panel(PanelStyle::Hud).view(card))
        .on_launch(move || {
            let mtm = MainThreadMarker::new().unwrap();
            patch_panel(mtm);
            install_status_item(mtm);
            register_hotkey();
            // Ferrokit 启动时 activateIgnoringOtherApps(true)；这里还回前台。
            NSApplication::sharedApplication(mtm).deactivate();
            spawn_local(async {
                for _ in 0..3 {
                    sleep(Duration::from_millis(150)).await;
                    let mtm = MainThreadMarker::new().unwrap();
                    NSApplication::sharedApplication(mtm).deactivate();
                    if NSApplication::sharedApplication(mtm).isActive() {
                        PREV.with_borrow(|p| {
                            if let Some(a) = p {
                                a.activateWithOptions(NSApplicationActivationOptions::empty());
                            }
                        });
                    }
                }
            })
            .detach();
            emit("launched");
            if self_check {
                spawn_local(async {
                    sleep(Duration::from_millis(900)).await;
                    emit("pre_toggle");
                    sleep(Duration::from_millis(100)).await;
                    toggle("self_check_toggle");
                    sleep(Duration::from_secs(1)).await;
                    emit("self_check_done");
                    let ok = PANEL.with_borrow(|p| p.as_ref().is_some_and(|w| w.ns().isVisible() && !w.ns().hidesOnDeactivate()));
                    eprintln!("[check] panel_visible_and_no_autohide {}", if ok { "PASS" } else { "FAIL" });
                    if !ok {
                        std::process::exit(1);
                    }
                    quit();
                })
                .detach();
            }
        })
        .run();
}
