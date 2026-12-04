// PROTOTYPE: objc2 + tray-icon + global-hotkey 吊栏面板原型（用完即弃）
use std::cell::RefCell;
use std::path::PathBuf;

use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{Error as HkError, GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, sel, AllocAnyThread, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSDragOperation,
    NSDraggingContext, NSDraggingItem, NSDraggingSource, NSEvent, NSPanel, NSPasteboardWriting,
    NSTextField, NSView, NSWindowCollectionBehavior, NSWindowStyleMask, NSWorkspace,
};
use objc2_foundation::{
    NSArray, NSDate, NSPoint, NSRect, NSSize, NSString, NSTimer, NSURL,
};
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

struct Ctx {
    panel: Retained<NSPanel>,
    _tray: TrayIcon,
    _mgr: GlobalHotKeyManager,
    toggle_id: tray_icon::menu::MenuId,
    quit_id: tray_icon::menu::MenuId,
    hotkey_id: u32,
    out: PathBuf,
    ticks: u32,
    self_check: bool,
}
thread_local! { static CTX: RefCell<Option<Ctx>> = const { RefCell::new(None) }; }

struct DragIvars {
    url: Retained<NSURL>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "ProtoDragView"]
    #[ivars = DragIvars]
    struct DragView;

    impl DragView {
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _e: Option<&NSEvent>) -> bool { true }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let url = self.ivars().url.clone();
            let writer: &ProtocolObject<dyn NSPasteboardWriting> = ProtocolObject::from_ref(&*url);
            let item = NSDraggingItem::initWithPasteboardWriter(NSDraggingItem::alloc(), writer);
            let f = self.bounds();
            unsafe { item.setDraggingFrame_contents(f, None) };
            let items = NSArray::from_retained_slice(&[item]);
            let src: &ProtocolObject<dyn NSDraggingSource> = ProtocolObject::from_ref(self);
            let _ = self.beginDraggingSessionWithItems_event_source(&items, event, src);
            emit("drag_begin");
        }
    }

    unsafe impl NSObjectProtocol for DragView {}

    unsafe impl NSDraggingSource for DragView {
        #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
        fn source_mask(&self, _s: &objc2_app_kit::NSDraggingSession, _c: NSDraggingContext) -> NSDragOperation {
            NSDragOperation::Copy
        }
    }
);

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ProtoDelegate"]
    struct Delegate;

    impl Delegate {
        #[unsafe(method(tick:))]
        fn tick(&self, _t: &NSTimer) { on_tick(); }
    }
    unsafe impl NSObjectProtocol for Delegate {}
);

fn json_esc(s: &str) -> String { s.replace('\\', "\\\\").replace('"', "\\\"") }

fn emit(event: &str) {
    CTX.with(|c| {
        let c = c.borrow();
        let Some(c) = c.as_ref() else { return };
        let mtm = MainThreadMarker::new().unwrap();
        let app = NSApplication::sharedApplication(mtm);
        let front = NSWorkspace::sharedWorkspace()
            .frontmostApplication()
            .and_then(|a| a.bundleIdentifier())
            .map(|s| s.to_string());
        let front = match front { Some(s) => format!("\"{}\"", json_esc(&s)), None => "null".into() };
        let ts = NSDate::now().timeIntervalSince1970();
        let line = format!(
            "{{\"event\":\"{}\",\"panel_visible\":{},\"app_is_active\":{},\"frontmost_bundle_id\":{},\"panel_level\":{},\"hides_on_deactivate\":{},\"collection_behavior\":{},\"ts\":{:.3}}}",
            event, c.panel.isVisible(), app.isActive(), front, c.panel.level(),
            c.panel.hidesOnDeactivate(), c.panel.collectionBehavior().0, ts
        );
        println!("{line}");
        let _ = std::fs::write(&c.out, format!("{line}\n"));
    });
}

fn toggle(reason: &str) {
    let visible = CTX.with(|c| {
        let c = c.borrow();
        let c = c.as_ref().unwrap();
        if c.panel.isVisible() { c.panel.orderOut(None); } else { c.panel.orderFrontRegardless(); }
        c.panel.isVisible()
    });
    emit(&format!("{}:{}", reason, if visible { "panel_shown" } else { "panel_hidden" }));
}

fn on_tick() {
    // 轮询三个接收器（主线程）
    while let Ok(ev) = GlobalHotKeyEvent::receiver().try_recv() {
        let id = CTX.with(|c| c.borrow().as_ref().unwrap().hotkey_id);
        if ev.id == id && ev.state == HotKeyState::Pressed { emit("hotkey"); toggle("hotkey"); }
    }
    while let Ok(ev) = TrayIconEvent::receiver().try_recv() {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
            toggle("tray_left_click");
        }
    }
    while let Ok(ev) = MenuEvent::receiver().try_recv() {
        let (t, q) = CTX.with(|c| { let c = c.borrow(); let c = c.as_ref().unwrap(); (c.toggle_id.clone(), c.quit_id.clone()) });
        if ev.id == t { emit("menu_toggle"); toggle("menu"); }
        else if ev.id == q {
            emit("menu_quit");
            let mtm = MainThreadMarker::new().unwrap();
            NSApplication::sharedApplication(mtm).terminate(None);
        }
    }
    let (ticks, sc) = CTX.with(|c| {
        let mut c = c.borrow_mut();
        let c = c.as_mut().unwrap();
        c.ticks += 1;
        (c.ticks, c.self_check)
    });
    if sc {
        if ticks == 10 { toggle("self_check"); }
        if ticks == 20 { emit("self_check_done"); std::process::exit(0); }
    }
}

fn make_icon() -> Icon {
    let (w, h) = (22u32, 22u32);
    let mut v = Vec::new();
    for y in 0..h { for x in 0..w {
        let on = y > 4 && y < 17 && x > 2 && x < 19;
        v.extend_from_slice(if on { &[0, 0, 0, 255] } else { &[0, 0, 0, 0] });
    } }
    Icon::from_rgba(v, w, h).unwrap()
}

fn main() {
    let self_check = std::env::args().any(|a| a == "--self-check");
    let mtm = MainThreadMarker::new().expect("main thread");
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);

    // 临时文件
    let mut tmp = PathBuf::from(std::env::var("TMPDIR").unwrap_or("/tmp".into()));
    tmp.push("proto-shelf-demo.md");
    std::fs::write(&tmp, "# proto shelf demo\n").unwrap();
    let url = NSURL::fileURLWithPath(&NSString::from_str(tmp.to_str().unwrap()));

    // 面板
    let (pw, ph) = (600.0, 120.0);
    let screen = objc2_app_kit::NSScreen::mainScreen(mtm).expect("screen");
    let vf = screen.visibleFrame();
    let rect = NSRect::new(
        NSPoint::new(vf.origin.x + (vf.size.width - pw) / 2.0, vf.origin.y + vf.size.height - ph),
        NSSize::new(pw, ph),
    );
    let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
    let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
        mtm.alloc::<NSPanel>(), rect, style, NSBackingStoreType::Buffered, false,
    );
    unsafe { panel.setReleasedWhenClosed(false) };
    panel.setFloatingPanel(true);
    panel.setHidesOnDeactivate(false);
    panel.setLevel(25); // NSStatusWindowLevel
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary,
    );
    let view = mtm.alloc::<DragView>().set_ivars(DragIvars { url });
    let view: Retained<DragView> = unsafe { msg_send![super(view), initWithFrame: NSRect::new(NSPoint::ZERO, NSSize::new(pw, ph))] };
    let label = NSTextField::labelWithString(&NSString::from_str("proto-shelf-demo.md  (drag me)"), mtm);
    label.setFrame(NSRect::new(NSPoint::new(20.0, 45.0), NSSize::new(560.0, 30.0)));
    view.addSubview(&label);
    panel.setContentView(Some(&view));

    // 托盘
    let menu = Menu::new();
    let t_item = MenuItem::new("切换吊栏", true, None);
    let q_item = MenuItem::new("退出", true, None);
    menu.append(&t_item).unwrap();
    menu.append(&q_item).unwrap();
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_icon(make_icon())
        .with_tooltip("proto-objc2")
        .build()
        .expect("tray");

    // 快捷键 ⌃⌥Space
    let mgr = GlobalHotKeyManager::new().expect("hotkey mgr");
    let hk = HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::Space);
    match mgr.register(hk) {
        Ok(()) => {}
        Err(HkError::AlreadyRegistered(_)) => println!("HOTKEY_CONFLICT"),
        Err(e) => println!("HOTKEY_CONFLICT {e:?}"),
    }

    let mut out = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    out.push("out");
    std::fs::create_dir_all(&out).unwrap();
    out.push("state.json");

    CTX.with(|c| {
        *c.borrow_mut() = Some(Ctx {
            panel, _tray: tray, _mgr: mgr, toggle_id: t_item.id().clone(), quit_id: q_item.id().clone(),
            hotkey_id: hk.id(), out, ticks: 0, self_check,
        })
    });
    emit("started");

    let delegate: Retained<Delegate> = unsafe { msg_send![mtm.alloc::<Delegate>(), init] };
    let _timer = unsafe {
        NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(
            0.1, &delegate, sel!(tick:), None, true,
        )
    };
    app.run();
}
