//! 吊栏画布：吊栏窗口的内容视图，接收拖入（文件、PNG、TIFF、文字）与 ⌘V 粘贴（任务单 03）。
//!
//! 拖入与粘贴都交给 `add_files::receive_pasteboard`，由核心按“文件 → PNG → TIFF → 文字”的
//! 优先级添加。画布本身不画任何东西（背景透明）。

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{define_class, msg_send, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSDragOperation, NSDraggingInfo, NSEvent, NSEventModifierFlags, NSPasteboardTypeFileURL,
    NSPasteboardTypePNG, NSPasteboardTypeString, NSPasteboardTypeTIFF, NSView,
};
use objc2_foundation::{NSArray, NSRect};

use crate::add_files;
use crate::app::with_app;

define_class!(
    /// 可接收拖放与 ⌘V 的画布视图。
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "AgentAssistantRSDropCanvas"]
    pub struct DropCanvas;

    impl DropCanvas {
        #[unsafe(method(draggingEntered:))]
        fn dragging_entered(&self, _sender: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            // 拖入期间不自动收起（任务单 05 约定）。
            with_app(|app| app.assistant.set_dragging(true));
            NSDragOperation::Copy
        }

        /// 指针拖出吊栏时不清“拖拽中”：鼠标键还按着，拖拽并未结束，吊栏不应中途收起
        /// （原版 `Shelf.swift:204`：draggingExited 不回调 onDragChanged）。
        /// 拖拽真正结束由 `performDragOperation` / `concludeDragOperation` / `draggingEnded:` 清除；
        /// 在别处结束的拖拽，核心在采样到鼠标键已松开时也会清除。
        #[unsafe(method(draggingExited:))]
        fn dragging_exited(&self, _sender: Option<&ProtocolObject<dyn NSDraggingInfo>>) {}

        /// 拖拽会话结束（放下或取消）。
        #[unsafe(method(draggingEnded:))]
        fn dragging_ended(&self, _sender: Option<&ProtocolObject<dyn NSDraggingInfo>>) {
            with_app(|app| app.assistant.set_dragging(false));
        }

        #[unsafe(method(concludeDragOperation:))]
        fn conclude_drag_operation(&self, _sender: Option<&ProtocolObject<dyn NSDraggingInfo>>) {
            with_app(|app| app.assistant.set_dragging(false));
        }

        #[unsafe(method(performDragOperation:))]
        fn perform_drag_operation(&self, sender: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            let pasteboard = sender.draggingPasteboard();
            with_app(|app| add_files::receive_pasteboard(app, &pasteboard)).is_some()
        }

        /// 画布可成为第一响应者：吊栏展开时把它设为第一响应者（与原版 `Shelf.swift:123` 一致）。
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        /// ⌘V：吊栏成为 key 窗口时粘贴；其他按键交给默认处理。
        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &NSEvent) -> bool {
            if is_paste_key(event) {
                crate::input_trace::trace("shelf.paste", || "performKeyEquivalent".into());
                with_app(add_files::paste_action).is_some()
            } else {
                let handled: bool = unsafe { msg_send![super(self), performKeyEquivalent: event] };
                handled
            }
        }
    }
);

/// 是否为 ⌘V：只看 ⌘ ⇧ ⌃ ⌥ 四个修饰键（忽略大写锁定、小键盘等标志），要求仅按下 ⌘。
pub fn is_paste_key(event: &NSEvent) -> bool {
    let mask = NSEventModifierFlags::Command
        | NSEventModifierFlags::Shift
        | NSEventModifierFlags::Control
        | NSEventModifierFlags::Option;
    event.modifierFlags() & mask == NSEventModifierFlags::Command
        && event
            .charactersIgnoringModifiers()
            .is_some_and(|chars| chars.to_string().eq_ignore_ascii_case("v"))
}

impl DropCanvas {
    /// 创建画布并登记可接收的拖放类型。输入：主线程标记与初始 frame。
    pub fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        let view: Retained<Self> = unsafe { msg_send![mtm.alloc::<Self>(), initWithFrame: frame] };
        let types = unsafe {
            NSArray::from_slice(&[
                NSPasteboardTypeFileURL,
                NSPasteboardTypePNG,
                NSPasteboardTypeTIFF,
                NSPasteboardTypeString,
            ])
        };
        view.registerForDraggedTypes(&types);
        view
    }
}
