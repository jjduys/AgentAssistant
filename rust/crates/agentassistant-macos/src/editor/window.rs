//! 编辑窗口与图片预览窗口的 AppKit 部分：窗口构造与窗口代理。
//! 业务流程（防抖保存、复用、移出）在上一级 `mod.rs`；这里只做界面对象。

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSBackingStoreType, NSColor, NSFont, NSFontWeightRegular, NSImage,
    NSImageScaling, NSImageView, NSTextDelegate, NSTextField, NSTextView, NSTextViewDelegate,
    NSView, NSWindow, NSWindowDelegate, NSWindowStyleMask, NSWindowTabbingMode,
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

    unsafe impl NSObjectProtocol for EditorDelegate {}

    unsafe impl NSWindowDelegate for EditorDelegate {
        #[unsafe(method(windowShouldClose:))]
        fn window_should_close(&self, sender: &NSWindow) -> bool {
            // 先结束输入法组字，让未提交的文字进入文本。
            sender.makeFirstResponder(None);
            super::on_should_close(&self.ivars().name, sender)
        }

        #[unsafe(method(windowDidBecomeKey:))]
        fn window_did_become_key(&self, _notification: &NSNotification) {
            super::on_became_key(&self.ivars().name);
        }

        /// 标签栏“＋”（原生“新建标签”）经响应链送到窗口代理；这里只入队，由事件泵处理。
        /// 任务单 13 在 `super::new_tab_requested` 里接上“新建 Markdown 笔记并在新标签打开”。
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
    // SAFETY: 参数均为有效值；窗口由 Retained 持有。
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            mtm.alloc::<NSWindow>(),
            rect,
            style,
            NSBackingStoreType::Buffered,
            false,
        )
    };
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
