//! 吊栏右侧“＋”添加按钮（任务单 03）：点击弹出与右键菜单相同的“新建 / 导入文件…”菜单。
//! 布局预留宽度见核心 `ShelfStripLayout::ADD_BUTTON_RESERVE`。

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSBezelStyle, NSButton, NSView};
use objc2_foundation::{NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};
use tray_icon::menu::ContextMenu as _;

use crate::app::with_app;
use crate::trigger::TriggerBlock;

/// 按钮边长。
pub const BUTTON_SIZE: f64 = 28.0;
/// 按钮右边缘离吊栏右边缘的距离。
const RIGHT_MARGIN: f64 = 6.0;

define_class!(
    /// 按钮的点击目标：取出菜单后在应用单例借用之外弹出（弹出期间菜单点击经通道回到事件泵）。
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "AgentAssistantRSAddButtonTarget"]
    struct AddButtonTarget;

    impl AddButtonTarget {
        #[unsafe(method(plusClicked:))]
        fn plus_clicked(&self, sender: &AnyObject) {
            let menu = with_app(|app| {
                // 弹出期间暂停自动收起、忽略外部点击（任务单 05 约定）。
                app.trigger.set_block(TriggerBlock::AddMenu, true);
                app.add_files.plus_menu().menu.clone()
            });
            if let Some(menu) = menu {
                let view = sender as *const AnyObject as *const std::ffi::c_void;
                // SAFETY: sender 是点击的 NSButton，弹出期间保持有效。
                unsafe { menu.show_context_menu_for_nsview(view, None) };
                with_app(|app| app.trigger.set_block(TriggerBlock::AddMenu, false));
            }
        }
    }

    unsafe impl NSObjectProtocol for AddButtonTarget {}
);

/// “＋”按钮及其点击目标。
pub struct AddButton {
    button: Retained<NSButton>,
    _target: Retained<AddButtonTarget>,
}

impl AddButton {
    /// 创建按钮并加到画布上。输入：主线程标记与画布。
    pub fn new(mtm: MainThreadMarker, canvas: &NSView) -> Self {
        let target: Retained<AddButtonTarget> =
            unsafe { msg_send![mtm.alloc::<AddButtonTarget>(), init] };
        let button = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str("+"),
                Some(&target),
                Some(sel!(plusClicked:)),
                mtm,
            )
        };
        button.setBezelStyle(NSBezelStyle::Circular);
        button.setToolTip(Some(&NSString::from_str("新建或导入文件")));
        canvas.addSubview(&button);
        Self {
            button,
            _target: target,
        }
    }

    /// 按画布大小摆放：贴右、垂直居中于卡片条。输入：画布尺寸与卡片条高度、上边距。
    pub fn layout(&self, canvas: NSSize, strip_height: f64, margin_y: f64) {
        let x = canvas.width - RIGHT_MARGIN - BUTTON_SIZE;
        let y = margin_y + (strip_height - BUTTON_SIZE) / 2.0;
        self.button.setFrame(NSRect::new(
            NSPoint::new(x, y),
            NSSize::new(BUTTON_SIZE, BUTTON_SIZE),
        ));
    }

    /// 按钮当前 frame（e2e 断言位置与尺寸用）。
    pub fn frame(&self) -> NSRect {
        self.button.frame()
    }
}
