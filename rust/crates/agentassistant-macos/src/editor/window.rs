//! 编辑窗口与图片预览窗口的 AppKit 部分：窗口构造与窗口代理。
//! 业务流程（防抖保存、复用、移出）在上一级 `mod.rs`；这里只做界面对象。

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly};
use std::cell::Cell;

use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSBackingStoreType, NSColor, NSEvent, NSEventType, NSFont,
    NSFontWeightRegular, NSImage, NSImageScaling, NSImageView, NSTextDelegate, NSTextField,
    NSTextView, NSTextViewDelegate, NSView, NSWindow, NSWindowDelegate, NSWindowStyleMask,
    NSWindowTabbingMode,
};
use objc2_foundation::{NSNotification, NSPoint, NSRect, NSSize, NSString, NSURL};

/// 窗口初始内容尺寸（点）。
pub const INITIAL_SIZE: (f64, f64) = (1000.0, 720.0);
/// 窗口最小内容尺寸（点）。
pub const MIN_SIZE: (f64, f64) = (620.0, 420.0);
/// 编辑窗口的标签组标识。
pub const TABBING_ID: &str = "local.agentassistant.rs.editor";
/// 底部状态行高度。
const STATUS_HEIGHT: f64 = 22.0;

/// 窗口代理的实例变量：托管文件名（窗口事件据此找到对应编辑窗口）。
pub struct DelegateIvars {
    name: String,
}

define_class!(
    /// 编辑 / 预览窗口的代理：把窗口与文本事件转给 `super::on_*`。
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "AgentAssistantRSEditorDelegate"]
    #[ivars = DelegateIvars]
    pub struct EditorDelegate;

    impl EditorDelegate {
        #[unsafe(method(toggleReading:))]
        fn toggle_reading(&self, _sender: &AnyObject) {
            super::reading::toggle(&self.ivars().name);
        }
    }

    unsafe impl NSObjectProtocol for EditorDelegate {}

    unsafe impl NSWindowDelegate for EditorDelegate {
        #[unsafe(method(windowShouldClose:))]
        fn window_should_close(&self, sender: &NSWindow) -> bool {
            // 先结束输入法组字，让未提交的文字进入文本。
            sender.makeFirstResponder(None);
            super::on_should_close(&self.ivars().name, sender)
        }

        /// 标签栏“＋”（原生“新建标签”）经响应链送到窗口代理；这里只入队，由事件泵处理。
        /// 事件泵经 `super::new_tab_requested` 接上“新建 Markdown 笔记并在新标签打开”。
        #[unsafe(method(newWindowForTab:))]
        fn new_window_for_tab(&self, _sender: Option<&AnyObject>) {
            super::push_card_action(super::CardAction::NewTab);
        }

        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _notification: &NSNotification) {
            super::on_will_close(&self.ivars().name);
        }
    }

    unsafe impl NSTextDelegate for EditorDelegate {
        #[unsafe(method(textDidChange:))]
        fn text_did_change(&self, _notification: &NSNotification) {
            super::on_text_changed(&self.ivars().name);
        }
    }

    unsafe impl NSTextViewDelegate for EditorDelegate {}
);

/// 按下后移动超过这个距离（点）就算拖动而不是点击（与 AppKit 常用的拖动起始距离同一量级）。
pub const CLICK_SLOP: f64 = 4.0;

/// 编辑窗口的实例变量：本次鼠标按下若落在标签栏的某个标签上，记下按下位置（窗口坐标）；
/// 按下后移动超过 [`CLICK_SLOP`] 即清空（这次是拖动）。抬起时仍在则是一次点击。
#[derive(Default)]
pub struct WindowIvars {
    tab_press: Cell<Option<NSPoint>>,
}

define_class!(
    /// 编辑 / 预览窗口：在标准 NSWindow 上只多做一件事——识别“用户用鼠标点击了标签栏上的标签”
    /// （任务单 17、18，规格 v1.5：编辑窗口内只有鼠标点击标签记访问，包括点击已选中的标签）。
    /// 事件照常交给 NSWindow 处理。点击 = 在标签（`NSTabButton`，不含其上的关闭按钮）上按下，抬起时
    /// 与按下位置相距不超过 [`CLICK_SLOP`]，且其间没有移动超过它；抬起处理完后通知 `super::on_tab_clicked`。
    /// 拖动标签（按下后移动）不算点击；拖动若被 AppKit 的跟踪循环接管、抬起事件不经过这里，同样不算。
    #[unsafe(super(NSWindow))]
    #[thread_kind = MainThreadOnly]
    #[name = "AgentAssistantRSEditorWindow"]
    #[ivars = WindowIvars]
    pub struct EditorNSWindow;

    impl EditorNSWindow {
        #[unsafe(method(sendEvent:))]
        fn send_event(&self, event: &NSEvent) {
            let kind = event.r#type();
            let at = event.locationInWindow();
            let press = &self.ivars().tab_press;
            match kind {
                NSEventType::LeftMouseDown => press.set(self.hits_tab(event).then_some(at)),
                // 按下后移动超过容差：这次是拖动，不再算点击。
                NSEventType::LeftMouseDragged if press.get().is_some_and(|from| moved(from, at)) => {
                    press.set(None)
                }
                _ => {}
            }
            // SAFETY: 调用父类同名方法，参数原样传递。
            let _: () = unsafe { msg_send![super(self), sendEvent: event] };
            // 抬起时一次点击才完成：此刻组里的选中标签就是用户点中的标签。
            if kind == NSEventType::LeftMouseUp
                && press.take().is_some_and(|from| !moved(from, at))
            {
                super::on_tab_clicked(self);
            }
        }
    }
);

/// 两个窗口坐标点之间的移动是否超过点击容差（超过即拖动）。
fn moved(from: NSPoint, to: NSPoint) -> bool {
    (to.x - from.x).hypot(to.y - from.y) > CLICK_SLOP
}

impl EditorNSWindow {
    /// 这次鼠标按下是否落在标签栏的某个标签上：在窗口边框视图上命中测试，命中视图为 `NSTabButton`。
    /// 标签上的关闭按钮、标签栏“＋”等其他控件不算。
    fn hits_tab(&self, event: &NSEvent) -> bool {
        let Some(content) = self.contentView() else {
            return false;
        };
        // SAFETY: 只读取内容视图的父视图（窗口边框视图）。
        let Some(frame_view) = (unsafe { content.superview() }) else {
            return false;
        };
        // 边框视图是窗口的根视图，其父坐标系即窗口坐标系。
        frame_view
            .hitTest(event.locationInWindow())
            .is_some_and(|hit| {
                hit.class()
                    .name()
                    .to_string_lossy()
                    .ends_with("NSTabButton")
            })
    }
}

/// 一个已构造好的窗口及其内部控件。
pub struct Built {
    pub window: Retained<NSWindow>,
    pub delegate: Retained<EditorDelegate>,
    /// 文本编辑窗口才有。
    pub text: Option<Retained<NSTextView>>,
    /// 图片预览窗口才有。
    pub image: Option<Retained<NSImageView>>,
    pub status: Retained<NSTextField>,
}

/// 空白窗口外壳：1000×720、最小 620×420、可关闭 / 最小化 / 缩放，标题为文件名。
fn make_window(mtm: MainThreadMarker, name: &str, path: &std::path::Path) -> Retained<NSWindow> {
    let style = NSWindowStyleMask::Titled
        | NSWindowStyleMask::Closable
        | NSWindowStyleMask::Miniaturizable
        | NSWindowStyleMask::Resizable;
    let rect = NSRect::new(NSPoint::ZERO, NSSize::new(INITIAL_SIZE.0, INITIAL_SIZE.1));
    let this = mtm
        .alloc::<EditorNSWindow>()
        .set_ivars(WindowIvars::default());
    // SAFETY: 参数均为有效值；窗口由 Retained 持有。
    let window: Retained<EditorNSWindow> = unsafe {
        msg_send![
            super(this),
            initWithContentRect: rect,
            styleMask: style,
            backing: NSBackingStoreType::Buffered,
            defer: false
        ]
    };
    let window = window.into_super();
    // SAFETY: 窗口由 Retained 持有，关闭时不应被 AppKit 额外释放。
    unsafe { window.setReleasedWhenClosed(false) };
    window.setTitle(&NSString::from_str(name));
    // 原生窗口标签：同一标识的编辑窗口合入同一标签组，偏好以标签打开。
    window.setTabbingIdentifier(&NSString::from_str(TABBING_ID));
    window.setTabbingMode(NSWindowTabbingMode::Preferred);
    window.setContentMinSize(NSSize::new(MIN_SIZE.0, MIN_SIZE.1));
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    window.setRepresentedURL(Some(&url));
    window.center();
    window
}

/// 底部状态行。
fn make_status(mtm: MainThreadMarker, width: f64, text: &str) -> Retained<NSTextField> {
    let status = NSTextField::labelWithString(&NSString::from_str(text), mtm);
    status.setFont(Some(&NSFont::systemFontOfSize(11.0)));
    status.setTextColor(Some(&NSColor::secondaryLabelColor()));
    status.setFrame(NSRect::new(
        NSPoint::new(16.0, 3.0),
        NSSize::new(width - 32.0, 16.0),
    ));
    status.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
    status
}

fn make_delegate(mtm: MainThreadMarker, name: &str) -> Retained<EditorDelegate> {
    let this = mtm.alloc::<EditorDelegate>().set_ivars(DelegateIvars {
        name: name.to_string(),
    });
    unsafe { msg_send![super(this), init] }
}

/// 构造纯文本编辑窗口（等宽 14 号、自动替换全关、可撤销）。
/// 输入：文件名、路径、初始文本、初始状态文案。
pub fn build_text(
    mtm: MainThreadMarker,
    name: &str,
    path: &std::path::Path,
    text: &str,
    status_text: &str,
) -> Built {
    let window = make_window(mtm, name, path);
    let delegate = make_delegate(mtm, name);
    window.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));

    let root = NSView::initWithFrame(
        mtm.alloc::<NSView>(),
        NSRect::new(NSPoint::ZERO, NSSize::new(INITIAL_SIZE.0, INITIAL_SIZE.1)),
    );
    window.setContentView(Some(&root));

    let scroll = NSTextView::scrollableTextView(mtm);
    scroll.setFrame(NSRect::new(
        NSPoint::new(0.0, STATUS_HEIGHT),
        NSSize::new(INITIAL_SIZE.0, INITIAL_SIZE.1 - STATUS_HEIGHT),
    ));
    scroll.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    let text_view = scroll
        .documentView()
        .and_then(|v| v.downcast::<NSTextView>().ok())
        .expect("scrollableTextView 的文档视图应是 NSTextView");
    text_view.setRichText(false);
    text_view.setAllowsUndo(true);
    text_view.setAutomaticQuoteSubstitutionEnabled(false);
    text_view.setAutomaticDashSubstitutionEnabled(false);
    text_view.setAutomaticTextReplacementEnabled(false);
    text_view.setContinuousSpellCheckingEnabled(false);
    text_view.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(
        14.0,
        unsafe { NSFontWeightRegular },
    )));
    text_view.setTextContainerInset(NSSize::new(22.0, 20.0));
    text_view.setString(&NSString::from_str(text));
    text_view.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    // 输入诊断追踪开启时换成只多记日志的子类；关闭时不做任何改动。
    crate::input_trace::attach_text_view(&text_view);
    root.addSubview(&scroll);

    let status = make_status(mtm, INITIAL_SIZE.0, status_text);
    root.addSubview(&status);
    window.makeFirstResponder(Some(&text_view));
    Built {
        window,
        delegate,
        text: Some(text_view),
        image: None,
        status,
    }
}

/// 构造图片预览窗口。输入：文件名、路径。图片无法解码时视图为空。
pub fn build_image(mtm: MainThreadMarker, name: &str, path: &std::path::Path) -> Built {
    let window = make_window(mtm, name, path);
    let delegate = make_delegate(mtm, name);
    window.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));

    let root = NSView::initWithFrame(
        mtm.alloc::<NSView>(),
        NSRect::new(NSPoint::ZERO, NSSize::new(INITIAL_SIZE.0, INITIAL_SIZE.1)),
    );
    window.setContentView(Some(&root));

    let image_view = NSImageView::initWithFrame(
        mtm.alloc::<NSImageView>(),
        NSRect::new(
            NSPoint::new(0.0, STATUS_HEIGHT),
            NSSize::new(INITIAL_SIZE.0, INITIAL_SIZE.1 - STATUS_HEIGHT),
        ),
    );
    image_view.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
    image_view.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    let image = NSImage::initWithContentsOfFile(
        mtm.alloc::<NSImage>(),
        &NSString::from_str(&path.to_string_lossy()),
    );
    image_view.setImage(image.as_deref());
    root.addSubview(&image_view);

    let status = make_status(mtm, INITIAL_SIZE.0, "图片预览");
    root.addSubview(&status);
    Built {
        window,
        delegate,
        text: None,
        image: Some(image_view),
        status,
    }
}
