//! 卡片视图：圆角底板 + 文本摘录或图片缩略图 + 文件名与访问时间；剪贴板历史卡片橙色边框并带角标。
//! 数据全部来自核心的 [`ShelfCard`] 视图模型（任务单 02）。
//!
//! 任务单 04：卡片根视图是自定义 NSView 子类 [`CardView`]——点击打开、移动超过 5 点开始拖出
//! （文件 URL、复制语义，被接收后记录访问）、悬停显示 × 并点击移出到废纸篓。
//! 鼠标事件只把动作放进 `crate::editor` 的待处理队列，由事件泵在安全的时刻执行
//! （避免在视图自己的事件方法里销毁视图）。

use std::cell::Cell;
use std::path::PathBuf;
use std::time::UNIX_EPOCH;

use agentassistant_core::shelf_policy::{ShelfCard, ShelfStripLayout};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{
    define_class, msg_send, sel, AllocAnyThread, DefinedClass, MainThreadMarker, MainThreadOnly,
    Message,
};
use objc2_app_kit::{
    NSAccessibility, NSBox, NSBoxType, NSButton, NSColor, NSDragOperation, NSDraggingContext,
    NSDraggingItem, NSDraggingSession, NSDraggingSource, NSEvent, NSFont, NSFontWeightMedium,
    NSFontWeightRegular, NSImage, NSImageScaling, NSImageView, NSLineBreakMode,
    NSPasteboardWriting, NSTextAlignment, NSTextField, NSTitlePosition, NSTrackingArea,
    NSTrackingAreaOptions, NSView, NSWorkspace,
};
use objc2_foundation::{
    NSArray, NSDate, NSDateFormatter, NSDateFormatterStyle, NSObjectProtocol, NSPoint, NSRect,
    NSSize, NSString, NSURL,
};

use crate::editor::{push_card_action, BatchOpen, CardAction};

/// 开始拖出所需的鼠标移动距离（点）。
const DRAG_THRESHOLD: f64 = 5.0;

/// 卡片作为拖拽源允许的操作：只复制（原文件留在吊栏里）。
pub fn drag_mask() -> NSDragOperation {
    NSDragOperation::Copy
}

/// [`CardView`] 的实例变量。
pub struct CardIvars {
    /// 托管文件名。
    name: String,
    /// 文件完整路径（拖出时作为文件 URL）。
    path: PathBuf,
    is_image: bool,
    /// 悬停时显示的 × 按钮。
    close: Retained<NSButton>,
    /// 按下时的位置（卡片坐标）。
    start: Cell<NSPoint>,
    /// 本次按下是否已开始拖出（拖出后松开不算点击）。
    dragged: Cell<bool>,
}

define_class!(
    /// 卡片根视图：点击、拖出、悬停 ×。
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "AgentAssistantRSCardView"]
    #[ivars = CardIvars]
    pub struct CardView;

    impl CardView {
        /// 吊栏是非激活面板：第一下点击就要生效。
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        /// 卡片是一个整体点击目标：落在卡片内的点（× 按钮除外）都命中卡片本身。
        /// 输入：父视图坐标中的点。输出：命中的视图；不在卡片内为 `None`。
        ///
        /// 原因（任务单 11）：吊栏不是 key 窗口时，AppKit 只问命中视图的 `acceptsFirstMouse:`；
        /// 命中摘录标签或缩略图（默认返回 NO）时第一下单击只用来让吊栏成为 key，卡片收不到点击。
        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> Option<Retained<NSView>> {
            // SAFETY: 调用 NSView 的 hitTest:，参数与返回值类型与其声明一致。
            let hit: Option<Retained<NSView>> = unsafe { msg_send![super(self), hitTest: point] };
            self.card_hit(hit)
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let point = self.convertPoint_fromView(event.locationInWindow(), None);
            self.ivars().start.set(point);
            self.ivars().dragged.set(false);
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            let ivars = self.ivars();
            if ivars.dragged.get() {
                return;
            }
            let point = self.convertPoint_fromView(event.locationInWindow(), None);
            let start = ivars.start.get();
            if (point.x - start.x).hypot(point.y - start.y) <= DRAG_THRESHOLD {
                return;
            }
            ivars.dragged.set(true);
            let item = self.dragging_item(point);
            let items = NSArray::from_retained_slice(&[item]);
            let source: &ProtocolObject<dyn NSDraggingSource> = ProtocolObject::from_ref(self);
            // 拖拽中吊栏不自动收起（任务单 05 约定）。
            crate::app::with_app(|app| app.assistant.set_dragging(true));
            let _ = self.beginDraggingSessionWithItems_event_source(&items, event, source);
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, _event: &NSEvent) {
            if !self.ivars().dragged.get() {
                self.activate();
            }
        }

        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _event: &NSEvent) {
            self.set_hovered(true);
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.set_hovered(false);
        }

        #[unsafe(method(updateTrackingAreas))]
        fn update_tracking_areas(&self) {
            let _: () = unsafe { msg_send![super(self), updateTrackingAreas] };
            for area in self.trackingAreas().iter() {
                self.removeTrackingArea(&area);
            }
            // SAFETY: owner 是本视图，实现了 mouseEntered: / mouseExited:；无 userInfo。
            let area = unsafe {
                NSTrackingArea::initWithRect_options_owner_userInfo(
                    NSTrackingArea::alloc(),
                    self.bounds(),
                    NSTrackingAreaOptions::MouseEnteredAndExited
                        | NSTrackingAreaOptions::ActiveAlways,
                    Some(self),
                    None,
                )
            };
            self.addTrackingArea(&area);
        }

        /// × 按钮的动作：移出到废纸篓。
        #[unsafe(method(closeClicked:))]
        fn close_clicked(&self, _sender: Option<&AnyObject>) {
            self.request_remove();
        }
    }

    unsafe impl NSObjectProtocol for CardView {}

    unsafe impl NSDraggingSource for CardView {
        #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
        fn source_mask(&self, _session: &NSDraggingSession, _context: NSDraggingContext) -> NSDragOperation {
            drag_mask()
        }

        #[unsafe(method(draggingSession:endedAtPoint:operation:))]
        fn drag_ended(&self, _session: &NSDraggingSession, _point: NSPoint, operation: NSDragOperation) {
            crate::app::with_app(|app| app.assistant.set_dragging(false));
            // 被其他应用接收（操作非空）才算一次访问。
            if operation != NSDragOperation::None {
                push_card_action(CardAction::DragAccepted(self.ivars().name.clone()));
            }
        }
    }
);

impl CardView {
    /// 构造。输入：卡片视图模型、frame。输出：未加入父视图的卡片根视图。
    fn create(mtm: MainThreadMarker, card: &ShelfCard, frame: NSRect) -> Retained<Self> {
        let close = NSButton::new(mtm);
        close.setFrame(NSRect::new(
            NSPoint::new(95.0, 47.0),
            NSSize::new(17.0, 17.0),
        ));
        close.setBordered(false);
        close.setImage(
            NSImage::imageWithSystemSymbolName_accessibilityDescription(
                &NSString::from_str("xmark.circle.fill"),
                Some(&NSString::from_str("移至废纸篓")),
            )
            .as_deref(),
        );
        close.setContentTintColor(Some(&NSColor::colorWithCalibratedWhite_alpha(0.35, 1.0)));
        close.setToolTip(Some(&NSString::from_str("将挂载副本移至废纸篓")));
        close.setHidden(true);
        let this = mtm.alloc::<Self>().set_ivars(CardIvars {
            name: card.name.clone(),
            path: card.path.clone(),
            is_image: card.is_image,
            close: close.clone(),
            start: Cell::new(NSPoint::ZERO),
            dragged: Cell::new(false),
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        // SAFETY: closeClicked: 在上面的 define_class 里实现，签名为 `-(void)closeClicked:(id)`。
        unsafe {
            close.setTarget(Some(&this));
            close.setAction(Some(sel!(closeClicked:)));
        }
        this
    }

    /// 把父类命中结果收拢为卡片本身（× 按钮及其内部除外）。输入：`NSView` 默认命中结果。
    fn card_hit(&self, hit: Option<Retained<NSView>>) -> Option<Retained<NSView>> {
        let hit = hit?;
        if hit.isDescendantOf(&self.ivars().close) {
            return Some(hit);
        }
        Some(self.retain().into_super())
    }

    /// 单击（mouseUp）：在这一刻快照卡片条可见的卡片，连同点中的这张一起放进打开请求（任务单 15）；
    /// 事件泵稍后按快照打开，其间吊栏刷新、滚动或数据变化都不影响这次打开的集合。
    fn activate(&self) {
        push_card_action(CardAction::Open(BatchOpen {
            names: self.visible_names_now(),
            selected: self.ivars().name.clone(),
        }));
    }

    /// 此刻卡片条可视区内的卡片文件名，左旧右新（不含折叠在两侧的）。
    /// 卡片条（父视图）的子视图按下标顺序就是全部卡片；可视区取其父视图（滚动视图的裁剪视图）的 bounds，
    /// 可见区间由核心卡片条布局按卡片中点计算（与折叠计数同一规则）。卡片不在卡片条里时只含自己。
    fn visible_names_now(&self) -> Vec<String> {
        // SAFETY: 只读取视图层级（父视图、子视图与 bounds），不修改。
        let strip = unsafe { self.superview() };
        let clip = strip.as_ref().and_then(|s| unsafe { s.superview() });
        let (Some(strip), Some(clip)) = (strip, clip) else {
            return vec![self.ivars().name.clone()];
        };
        let names: Vec<String> = strip
            .subviews()
            .iter()
            .filter_map(|v| v.downcast::<CardView>().ok())
            .map(|card| card.ivars().name.clone())
            .collect();
        let bounds = clip.bounds();
        let range =
            ShelfStripLayout::visible_range(names.len(), bounds.size.width, bounds.origin.x);
        names[range].to_vec()
    }

    /// 把这张卡片的文件移出（×）。
    fn request_remove(&self) {
        push_card_action(CardAction::Remove(self.ivars().name.clone()));
    }

    /// 悬停状态：只在悬停时显示 ×。
    fn set_hovered(&self, hovered: bool) {
        self.ivars().close.setHidden(!hovered);
    }

    /// 拖出项：文件 URL（NSURL 作为 pasteboard writer），拖拽图为缩略图或文件图标。
    /// 输入：指针在卡片内的位置。
    fn dragging_item(&self, point: NSPoint) -> Retained<NSDraggingItem> {
        let ivars = self.ivars();
        let url = NSURL::fileURLWithPath(&NSString::from_str(&ivars.path.to_string_lossy()));
        let writer: &ProtocolObject<dyn NSPasteboardWriting> = ProtocolObject::from_ref(&*url);
        let item = NSDraggingItem::initWithPasteboardWriter(NSDraggingItem::alloc(), writer);
        let path = NSString::from_str(&ivars.path.to_string_lossy());
        let image = if ivars.is_image {
            NSImage::initWithContentsOfFile(NSImage::alloc(), &path)
        } else {
            None
        }
        .unwrap_or_else(|| NSWorkspace::sharedWorkspace().iconForFile(&path));
        let frame = NSRect::new(
            NSPoint::new(point.x - 35.0, point.y - 25.0),
            NSSize::new(70.0, 50.0),
        );
        // SAFETY: contents 为 NSImage，是 AppKit 接受的拖拽图内容。
        unsafe { item.setDraggingFrame_contents(frame, Some(&*image)) };
        item
    }
}

/// 拖拽源配置快照（e2e 断言用）。
#[derive(Debug, Clone, PartialEq)]
pub struct DragSourceConfig {
    /// 视图是否响应拖拽源的“操作掩码”方法。
    pub is_dragging_source: bool,
    /// 操作掩码是否为复制。
    pub mask_is_copy: bool,
    /// 拖出项的 pasteboard writer 是否是文件 URL。
    pub item_is_file_url: bool,
    /// 拖出项文件 URL 的路径。
    pub item_path: String,
}

/// 一张卡片的视图集合。
pub struct Card {
    root: Retained<CardView>,
    body: Retained<NSBox>,
    name: Retained<NSTextField>,
    time: Retained<NSTextField>,
    /// 文本摘录标签（文本文件）。
    excerpt: Option<Retained<NSTextField>>,
    /// 缩略图视图（图片文件）。
    thumbnail: Option<Retained<NSImageView>>,
    /// 剪贴板历史角标。
    badge: Option<Retained<NSBox>>,
}

impl Card {
    /// 输入：核心卡片视图模型与在条带中的序号（左旧右新）。输出：已布局的卡片（尚未加入父视图）。
    pub fn new(mtm: MainThreadMarker, card: &ShelfCard, index: usize) -> Self {
        let width = ShelfStripLayout::CARD_WIDTH;
        let height = ShelfStripLayout::CARD_HEIGHT;
        let root = CardView::create(
            mtm,
            card,
            NSRect::new(
                NSPoint::new(ShelfStripLayout::card_x(index), 0.0),
                NSSize::new(width, height),
            ),
        );
        root.setToolTip(Some(&NSString::from_str(&card.tooltip)));
        root.setAccessibilityLabel(Some(&NSString::from_str(&card.accessibility_label)));

        // 底板：白色圆角，普通文件细灰边，剪贴板历史橙色边。
        let body_frame = NSRect::new(NSPoint::new(3.0, 15.0), NSSize::new(106.0, 46.0));
        let body = NSBox::initWithFrame(mtm.alloc::<NSBox>(), body_frame);
        body.setBoxType(NSBoxType::Custom);
        body.setTitlePosition(NSTitlePosition::NoTitle);
        body.setCornerRadius(10.0);
        body.setBorderWidth(1.0);
        body.setFillColor(&NSColor::whiteColor());
        let border = if card.is_clipboard_history {
            NSColor::systemOrangeColor()
        } else {
            NSColor::colorWithCalibratedWhite_alpha(0.0, 0.25)
        };
        body.setBorderColor(&border);
        root.addSubview(&body);

        let (mut excerpt, mut thumbnail) = (None, None);
        if card.is_image {
            let view = NSImageView::initWithFrame(
                mtm.alloc::<NSImageView>(),
                NSRect::new(NSPoint::new(5.0, 17.0), NSSize::new(102.0, 42.0)),
            );
            view.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
            let path = NSString::from_str(&card.path.to_string_lossy());
            let image = NSImage::initWithContentsOfFile(mtm.alloc::<NSImage>(), &path);
            view.setImage(image.as_deref());
            root.addSubview(&view);
            thumbnail = Some(view);
        } else {
            let label =
                NSTextField::wrappingLabelWithString(&NSString::from_str(&card.excerpt), mtm);
            // wrappingLabel 默认可选中：点击会被它拿去开始选字（字段编辑器成为第一响应者），
            // 卡片收不到 mouseDown/mouseUp，表现为“要点多次才能打开”（任务单 11）。摘录只用于展示。
            label.setSelectable(false);
            label.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(
                5.0,
                unsafe { NSFontWeightRegular },
            )));
            label.setTextColor(Some(&NSColor::blackColor()));
            label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
            label.setFrame(NSRect::new(
                NSPoint::new(8.0, 18.0),
                NSSize::new(96.0, 40.0),
            ));
            root.addSubview(&label);
            excerpt = Some(label);
        }

        // 剪贴板历史角标：橙色小圆角方块 + 剪贴板符号。
        let badge = card.is_clipboard_history.then(|| {
            let badge = NSBox::initWithFrame(
                mtm.alloc::<NSBox>(),
                NSRect::new(NSPoint::new(87.0, 19.0), NSSize::new(18.0, 18.0)),
            );
            badge.setBoxType(NSBoxType::Custom);
            badge.setTitlePosition(NSTitlePosition::NoTitle);
            badge.setCornerRadius(5.0);
            badge.setBorderWidth(0.0);
            badge.setFillColor(&NSColor::systemOrangeColor());
            root.addSubview(&badge);
            let symbol = NSImage::imageWithSystemSymbolName_accessibilityDescription(
                &NSString::from_str("doc.on.clipboard.fill"),
                Some(&NSString::from_str("剪贴板历史")),
            );
            let icon = NSImageView::initWithFrame(
                mtm.alloc::<NSImageView>(),
                NSRect::new(NSPoint::new(90.0, 22.0), NSSize::new(12.0, 12.0)),
            );
            icon.setImage(symbol.as_deref());
            icon.setContentTintColor(Some(&NSColor::whiteColor()));
            root.addSubview(&icon);
            badge
        });

        // 文件名（左）与访问时间（右），白字，悬在半透明背景之上。
        let name = NSTextField::labelWithString(&NSString::from_str(&card.name), mtm);
        name.setFont(Some(&NSFont::systemFontOfSize_weight(8.0, unsafe {
            NSFontWeightMedium
        })));
        name.setTextColor(Some(&NSColor::whiteColor()));
        name.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
        name.setFrame(NSRect::new(NSPoint::new(3.0, 2.0), NSSize::new(62.0, 11.0)));
        root.addSubview(&name);

        let time = NSTextField::labelWithString(&NSString::from_str(&format_time(card)), mtm);
        time.setFont(Some(&NSFont::systemFontOfSize(7.0)));
        time.setTextColor(Some(&NSColor::colorWithCalibratedWhite_alpha(1.0, 0.85)));
        time.setAlignment(NSTextAlignment::Right);
        time.setFrame(NSRect::new(
            NSPoint::new(65.0, 2.0),
            NSSize::new(44.0, 10.0),
        ));
        root.addSubview(&time);

        // × 按钮放在最上层，悬停时才显示。
        root.addSubview(&root.ivars().close);

        Self {
            root,
            body,
            name,
            time,
            excerpt,
            thumbnail,
            badge,
        }
    }

    /// 卡片根视图。
    pub fn view(&self) -> &NSView {
        &self.root
    }

    /// 卡片根视图在条带文档视图中的 frame（折叠计数用）。
    pub fn frame(&self) -> NSRect {
        self.root.frame()
    }

    /// 标签上显示的文件名。
    pub fn title(&self) -> String {
        self.name.stringValue().to_string()
    }

    /// 标签上显示的访问时间文本。
    pub fn time_text(&self) -> String {
        self.time.stringValue().to_string()
    }

    /// 文本摘录标签里的文字；图片卡片为 `None`。
    pub fn excerpt_text(&self) -> Option<String> {
        self.excerpt.as_ref().map(|l| l.stringValue().to_string())
    }

    /// 图片卡片是否成功载入缩略图；文本卡片为 `None`。
    pub fn has_thumbnail(&self) -> Option<bool> {
        self.thumbnail.as_ref().map(|v| v.image().is_some())
    }

    /// 底板边框是否为橙色（剪贴板历史样式）。
    pub fn border_is_orange(&self) -> bool {
        self.body.borderColor() == NSColor::systemOrangeColor()
    }

    /// 剪贴板角标是否存在。
    pub fn has_badge(&self) -> bool {
        self.badge.is_some()
    }

    // —— 交互（e2e 经这些方法走与鼠标事件相同的处理）——

    /// × 按钮当前是否隐藏。
    pub fn close_button_hidden(&self) -> bool {
        self.root.ivars().close.isHidden()
    }

    /// 模拟鼠标进入 / 离开卡片。
    pub fn set_hovered(&self, hovered: bool) {
        self.root.set_hovered(hovered);
    }

    /// 模拟一次点击（按下后未拖动就松开）。
    pub fn click(&self) {
        self.root.activate();
    }

    /// 模拟点击 ×：走按钮真实的 target/action。
    pub fn click_close(&self) {
        // SAFETY: 按钮的 target/action 是本卡片的 closeClicked:。
        unsafe { self.root.ivars().close.performClick(None) };
    }

    /// 拖拽源配置：真实视图的方法响应、操作掩码与拖出项内容。
    pub fn drag_source_config(&self) -> DragSourceConfig {
        let item = self.root.dragging_item(NSPoint::new(50.0, 40.0));
        let object = item.item();
        let url = object.downcast_ref::<NSURL>();
        DragSourceConfig {
            is_dragging_source: self.root.respondsToSelector(sel!(
                draggingSession:sourceOperationMaskForDraggingContext:
            )),
            mask_is_copy: drag_mask() == NSDragOperation::Copy,
            item_is_file_url: url.is_some_and(|u| u.isFileURL()),
            item_path: url
                .and_then(|u| u.path())
                .map(|p| p.to_string())
                .unwrap_or_default(),
        }
    }

    /// 悬停提示。
    pub fn tooltip(&self) -> String {
        self.root
            .toolTip()
            .map(|t| t.to_string())
            .unwrap_or_default()
    }
}

/// 访问时间的本地短时间文本（只含时分，与原版 `DateFormatter` 的 `.none/.short` 一致）。
fn format_time(card: &ShelfCard) -> String {
    let secs = card
        .last_accessed
        .duration_since(UNIX_EPOCH)
        .map_or_else(|e| -e.duration().as_secs_f64(), |d| d.as_secs_f64());
    let date = NSDate::dateWithTimeIntervalSince1970(secs);
    NSDateFormatter::localizedStringFromDate_dateStyle_timeStyle(
        &date,
        NSDateFormatterStyle::NoStyle,
        NSDateFormatterStyle::ShortStyle,
    )
    .to_string()
}
