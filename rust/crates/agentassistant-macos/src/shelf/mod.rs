//! 吊栏面板：非激活 NSPanel（无边框、透明、floating 层级、所有空间、全屏辅助、不随失活隐藏），
//! 展开时 `orderFrontRegardless`，不抢当前应用焦点（用户故事 10、11）。
//!
//! 任务单 02：位置与卡片内容全部来自核心（`Assistant::shelf_frame` / `shelf_view`）；
//! 卡片条左旧右新，最多显示 7 张，超出折叠在两侧并显示“‹ 更早 N”/“更新 N ›”，展开时停在最新一端，
//! 鼠标停在左右边缘自动滚动，空吊栏显示空态文案，可见时每 2 秒按签名刷新（内容不变不重建）。
//! 03 接粘贴/拖入；04 接卡片点击/拖出/移出；05 接触发角、自动收起与外部点击。卡片视图在 `card.rs`。

mod add_button;
mod card;
mod drop_canvas;

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use agentassistant_core::ports::Clock;

use agentassistant_core::shelf_policy::{Point, Rect, ShelfStripLayout, ShelfView, EMPTY_TEXT};
use objc2::rc::Retained;
use objc2::{define_class, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSColor, NSEvent, NSFloatingWindowLevel, NSFont, NSFontWeightMedium,
    NSPanel, NSScreen, NSScrollView, NSScrollerStyle, NSTextAlignment, NSTextField, NSView,
    NSWindow, NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use crate::app::App;
use add_button::AddButton;
pub use card::Card;
use drop_canvas::DropCanvas;

/// 可见时刷新卡片的间隔（用户故事 18）。
const REFRESH_INTERVAL: Duration = Duration::from_secs(2);
/// 卡片条上下留白。
const STRIP_MARGIN_Y: f64 = 4.0;
/// 折叠提示标签的尺寸与离卡片条的间距。
const FOLD_LABEL_WIDTH: f64 = 70.0;
const FOLD_LABEL_HEIGHT: f64 = 14.0;
const FOLD_LABEL_GAP: f64 = 6.0;

define_class!(
    /// 吊栏面板：可成为 key（接收 ⌘V、Esc，任务单 03/05），不可成为 main。
    #[unsafe(super(NSPanel))]
    #[thread_kind = MainThreadOnly]
    #[name = "AgentAssistantRSShelfPanel"]
    pub struct ShelfPanel;

    impl ShelfPanel {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key_window(&self) -> bool {
            true
        }

        #[unsafe(method(canBecomeMainWindow))]
        fn can_become_main_window(&self) -> bool {
            false
        }
    }
);

/// 面板的窗口特性快照（e2e 断言用）。
#[derive(Debug, Clone, Copy)]
pub struct PanelTraits {
    pub non_activating: bool,
    pub hides_on_deactivate: bool,
    pub joins_all_spaces: bool,
    pub full_screen_auxiliary: bool,
    pub level: isize,
}

/// 核心矩形 → AppKit 矩形。
fn ns_rect(r: Rect) -> NSRect {
    NSRect::new(NSPoint::new(r.x, r.y), NSSize::new(r.width, r.height))
}

/// AppKit 矩形 → 核心矩形。
fn core_rect(r: NSRect) -> Rect {
    Rect {
        x: r.origin.x,
        y: r.origin.y,
        width: r.size.width,
        height: r.size.height,
    }
}

/// 吊栏所在屏幕（主屏）的可见区（不含菜单栏与 Dock）；取不到屏幕时用 1280×800。
pub fn visible_frame(mtm: MainThreadMarker) -> Rect {
    let visible = NSScreen::mainScreen(mtm)
        .map(|screen| screen.visibleFrame())
        .unwrap_or(NSRect::new(NSPoint::ZERO, NSSize::new(1280.0, 800.0)));
    core_rect(visible)
}

/// 折叠提示标签：白字小号。
fn fold_label(
    mtm: MainThreadMarker,
    alignment: NSTextAlignment,
    tip: &str,
) -> Retained<NSTextField> {
    let label = NSTextField::labelWithString(&NSString::from_str(""), mtm);
    label.setFont(Some(&NSFont::systemFontOfSize_weight(10.0, unsafe {
        NSFontWeightMedium
    })));
    label.setTextColor(Some(&NSColor::colorWithCalibratedWhite_alpha(1.0, 0.75)));
    label.setAlignment(alignment);
    label.setToolTip(Some(&NSString::from_str(tip)));
    label.setHidden(true);
    label
}

/// 吊栏：面板 + 卡片条。
pub struct Shelf {
    mtm: MainThreadMarker,
    panel: Retained<ShelfPanel>,
    canvas: Retained<NSView>,
    scroll: Retained<NSScrollView>,
    /// 卡片条的文档视图，承载全部卡片。
    strip: Retained<NSView>,
    older_label: Retained<NSTextField>,
    newer_label: Retained<NSTextField>,
    empty_label: Retained<NSTextField>,
    /// 右侧“＋”添加按钮（任务单 03）。
    add_button: AddButton,
    cards: Vec<Card>,
    /// 上次重建所用的核心签名。
    signature: Option<String>,
    /// 卡片重建次数（e2e 断言“内容不变不重建”用）。
    rebuilds: usize,
    /// 最近一次实际展开时的面板位置（所在屏幕决定宽度）；从未展开为 `None`。
    expanded: Option<Rect>,
    /// 刷新周期用的时钟（与核心同一个；e2e 下可冻结、推进）。
    clock: Arc<dyn Clock>,
    last_refresh: SystemTime,
    /// 展开前持有键盘焦点的本应用编辑窗口；吊栏从 key 状态收起时把 key 还给它（规格 v1.6）。
    return_key: Option<Retained<NSWindow>>,
}

impl Shelf {
    /// 创建（不显示）吊栏面板。输入：主线程标记与时钟（定期刷新按它计时）。
    pub fn new(mtm: MainThreadMarker, clock: Arc<dyn Clock>) -> Self {
        let frame = NSRect::new(
            NSPoint::ZERO,
            NSSize::new(1000.0, ShelfStripLayout::CARD_HEIGHT + 8.0),
        );
        let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
        let panel: Retained<ShelfPanel> = unsafe {
            objc2::msg_send![
                mtm.alloc::<ShelfPanel>(),
                initWithContentRect: frame,
                styleMask: style,
                backing: NSBackingStoreType::Buffered,
                defer: false
            ]
        };
        // SAFETY: 面板由 Retained 持有，关闭时不应被 AppKit 额外释放。
        unsafe { panel.setReleasedWhenClosed(false) };
        panel.setFloatingPanel(true);
        panel.setHidesOnDeactivate(false);
        panel.setLevel(NSFloatingWindowLevel);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setHasShadow(false);

        let canvas = DropCanvas::new(mtm, frame).into_super();
        panel.setContentView(Some(&canvas));

        let scroll = NSScrollView::initWithFrame(mtm.alloc::<NSScrollView>(), NSRect::ZERO);
        scroll.setDrawsBackground(false);
        scroll.setHasVerticalScroller(false);
        scroll.setHasHorizontalScroller(true);
        scroll.setAutohidesScrollers(true);
        scroll.setScrollerStyle(NSScrollerStyle::Overlay);
        let strip = NSView::initWithFrame(mtm.alloc::<NSView>(), NSRect::ZERO);
        scroll.setDocumentView(Some(&strip));
        canvas.addSubview(&scroll);

        let older_label = fold_label(mtm, NSTextAlignment::Right, "鼠标移到左侧查看更早的文件");
        let newer_label = fold_label(mtm, NSTextAlignment::Left, "鼠标移到右侧回到最新的文件");
        canvas.addSubview(&older_label);
        canvas.addSubview(&newer_label);

        let empty_label = NSTextField::labelWithString(&NSString::from_str(EMPTY_TEXT), mtm);
        empty_label.setFont(Some(&NSFont::systemFontOfSize_weight(11.0, unsafe {
            NSFontWeightMedium
        })));
        empty_label.setTextColor(Some(&NSColor::colorWithCalibratedWhite_alpha(1.0, 0.65)));
        empty_label.setAlignment(NSTextAlignment::Center);
        empty_label.setHidden(true);
        canvas.addSubview(&empty_label);

        let add_button = AddButton::new(mtm, &canvas);

        Self {
            mtm,
            panel,
            canvas,
            scroll,
            strip,
            older_label,
            newer_label,
            empty_label,
            add_button,
            cards: Vec::new(),
            signature: None,
            rebuilds: 0,
            expanded: None,
            last_refresh: clock.now(),
            clock,
            return_key: None,
        }
    }

    /// 吊栏是否可见。
    /// 吊栏画布视图（e2e 直接向它发拖放回调用）。
    pub fn canvas(&self) -> &NSView {
        &self.canvas
    }

    pub fn is_visible(&self) -> bool {
        self.panel.isVisible()
    }

    /// 吊栏面板是否声明可成为 key 窗口（e2e 在锁屏时的降级断言）。
    pub fn can_become_key(&self) -> bool {
        self.panel.canBecomeKeyWindow()
    }

    /// 吊栏面板是否为 key 窗口（能接收 ⌘V、Esc）。
    pub fn is_key(&self) -> bool {
        self.panel.isKeyWindow()
    }

    /// 摆到给定位置、按视图模型重建卡片并展开（不激活本应用）。
    /// 输入：核心算出的吊栏窗口位置与卡片视图；`take_key` 为假时照常显示但不成为 key 窗口
    /// （本应用的编辑窗口正在组字，规格 v1.6：保住正在输入的文字优先，这次展开收不到 ⌘V、Esc）；
    /// `return_to` 为展开前持有键盘焦点的本应用编辑窗口，收起时由 [`Shelf::hide_returning_key`] 交回
    /// （已展开时再次调用保留原来记下的窗口）。
    pub fn present(
        &mut self,
        frame: Rect,
        view: &ShelfView,
        take_key: bool,
        return_to: Option<Retained<NSWindow>>,
    ) {
        if !self.is_visible() {
            self.return_key = return_to;
        }
        self.expanded = Some(frame);
        self.panel.setFrame_display(ns_rect(frame), false);
        self.canvas
            .setFrame(NSRect::new(NSPoint::ZERO, ns_rect(frame).size));
        self.rebuild(view);
        crate::input_trace::trace("shelf.present", || {
            if take_key {
                "makeKeyWindow".into()
            } else {
                "keep-key(composing)".into()
            }
        });
        self.panel.orderFrontRegardless();
        // 非激活面板成为 key 窗口不会激活本应用，但能接收 ⌘V（任务单 03）。
        if take_key {
            self.panel.makeKeyWindow();
            // 与原版一致：让画布成为第一响应者，⌘V 与按键才有确定的去处。
            self.panel.makeFirstResponder(Some(&self.canvas));
        }
        self.last_refresh = self.clock.now();
    }

    /// 刷新：签名与上次相同则什么都不做；不同则重建卡片并回到最新一端。
    pub fn update(&mut self, view: &ShelfView) {
        self.last_refresh = self.clock.now();
        if self.signature.as_deref() != Some(&view.signature) {
            self.rebuild(view);
        }
    }

    /// 记一次刷新尝试（失败时也推迟下一次）。
    fn touch_refresh(&mut self) {
        self.last_refresh = self.clock.now();
    }

    /// 是否到了定期刷新的时间（系统时间被往回调时也视为到期，刷新后重新计时）。
    fn refresh_due(&self) -> bool {
        self.clock
            .now()
            .duration_since(self.last_refresh)
            .map_or(true, |elapsed| elapsed >= REFRESH_INTERVAL)
    }

    /// 吊栏实际展开所在的位置：正展开时为当前位置，收起时为最近一次展开的位置（所在屏幕与宽度），
    /// 从未展开过为 `None`（任务单 17：“默认展示”的卡片数量按它计算，与展开时的布局一致）。
    pub fn expanded_frame(&self) -> Option<Rect> {
        self.expanded
    }

    /// 收起吊栏（不归还键盘焦点：打开文件等随后会让别的窗口成为 key 的路径用它）。
    pub fn hide(&mut self) {
        self.hide_returning_key();
    }

    /// 收起吊栏。输出：吊栏收起前是 key 窗口、且展开前键盘焦点在本应用某个编辑窗口上时为该窗口
    /// （由调用方确认窗口仍在后把 key 还给它），否则为 `None`。
    pub fn hide_returning_key(&mut self) -> Option<Retained<NSWindow>> {
        let return_to = self.return_key.take().filter(|_| self.is_key());
        if self.is_visible() {
            crate::input_trace::trace("shelf.hide", || {
                format!("return-key={}", return_to.is_some())
            });
        }
        self.panel.orderOut(None);
        return_to
    }

    /// 鼠标停在卡片条左/右边缘时向更早/更新的文件滚动一步（每个事件泵周期调用一次）。
    /// 输入：指针的屏幕坐标。规则见核心 `ShelfStripLayout::auto_scroll_target`。
    pub fn auto_scroll_toward(&mut self, pointer: Point) {
        if !self.is_visible() || self.cards.is_empty() {
            return;
        }
        let clip = self.scroll.contentView();
        let current = clip.bounds().origin.x;
        let max_offset = (self.strip.frame().size.width - clip.bounds().size.width).max(0.0);
        let strip_in_window = self.scroll.convertRect_toView(self.scroll.bounds(), None);
        let strip_on_screen = core_rect(self.panel.convertRectToScreen(strip_in_window));
        let target =
            ShelfStripLayout::auto_scroll_target(pointer, strip_on_screen, current, max_offset);
        if target != current {
            self.scroll_to(target);
        }
    }

    fn scroll_to(&mut self, offset: f64) {
        let clip = self.scroll.contentView();
        clip.scrollToPoint(NSPoint::new(offset, 0.0));
        self.scroll.reflectScrolledClipView(&clip);
        self.update_fold_labels();
    }

    /// 当前折叠在左侧（更早）与右侧（更新）的卡片数：以卡片中点是否落在可视区内判定。
    pub fn folded_counts(&self) -> (usize, usize) {
        let bounds = self.scroll.contentView().bounds();
        let (origin, width) = (bounds.origin.x, bounds.size.width);
        let mids = self.cards.iter().map(|c| {
            let f = c.frame();
            f.origin.x + f.size.width / 2.0
        });
        let (mut older, mut newer) = (0, 0);
        for mid in mids {
            if mid < origin {
                older += 1;
            } else if mid > origin + width {
                newer += 1;
            }
        }
        (older, newer)
    }

    fn update_fold_labels(&self) {
        let (older, newer) = self.folded_counts();
        self.older_label
            .setStringValue(&NSString::from_str(&format!("‹ 更早 {older}")));
        self.older_label.setHidden(older == 0);
        self.newer_label
            .setStringValue(&NSString::from_str(&format!("更新 {newer} ›")));
        self.newer_label.setHidden(newer == 0);
    }

    /// 按视图模型重建卡片条并布局（见模块说明）。
    fn rebuild(&mut self, view: &ShelfView) {
        crate::input_trace::trace("shelf.rebuild", || format!("cards={}", view.cards.len()));
        self.signature = Some(view.signature.clone());
        self.rebuilds += 1;
        for card in self.cards.drain(..) {
            card.view().removeFromSuperview();
        }

        let canvas = self.canvas.frame().size;
        let total = view.cards.len();
        let available = ShelfStripLayout::available_width(canvas.width);
        let visible = ShelfStripLayout::visible_count(total, available);
        let strip_width = ShelfStripLayout::width(visible);
        // 卡片条居中，但不侵占两侧折叠提示与右侧添加按钮的预留区。
        let gutter = ShelfStripLayout::FOLD_GUTTER;
        let max_x = canvas.width - ShelfStripLayout::ADD_BUTTON_RESERVE - gutter - strip_width;
        let x = ((canvas.width - strip_width) / 2.0).min(max_x).max(gutter);
        let height = ShelfStripLayout::CARD_HEIGHT;
        self.scroll.setFrame(NSRect::new(
            NSPoint::new(x, STRIP_MARGIN_Y),
            NSSize::new(strip_width, height),
        ));

        let doc_width = ShelfStripLayout::width(total).max(strip_width);
        self.strip
            .setFrame(NSRect::new(NSPoint::ZERO, NSSize::new(doc_width, height)));
        for (index, card) in view.cards.iter().enumerate() {
            let card = Card::new(self.mtm, card, index);
            self.strip.addSubview(card.view());
            self.cards.push(card);
        }

        // 左旧右新：初始停在最新的一端。
        let offset = ShelfStripLayout::newest_offset(total, strip_width);
        let clip = self.scroll.contentView();
        clip.scrollToPoint(NSPoint::new(offset, 0.0));
        self.scroll.reflectScrolledClipView(&clip);

        let label_y = STRIP_MARGIN_Y + height / 2.0 - FOLD_LABEL_HEIGHT / 2.0 - 6.0;
        self.older_label.setFrame(NSRect::new(
            NSPoint::new(x - FOLD_LABEL_GAP - FOLD_LABEL_WIDTH, label_y),
            NSSize::new(FOLD_LABEL_WIDTH, FOLD_LABEL_HEIGHT),
        ));
        self.newer_label.setFrame(NSRect::new(
            NSPoint::new(x + strip_width + FOLD_LABEL_GAP, label_y),
            NSSize::new(FOLD_LABEL_WIDTH, FOLD_LABEL_HEIGHT),
        ));
        self.empty_label.setFrame(NSRect::new(
            NSPoint::new(0.0, STRIP_MARGIN_Y + height / 2.0 - 8.0),
            NSSize::new(canvas.width, 16.0),
        ));
        self.empty_label.setHidden(total != 0);
        self.add_button.layout(canvas, height, STRIP_MARGIN_Y);
        self.update_fold_labels();
    }

    // —— 只读查询（e2e 读取真实视图状态）——

    /// 当前卡片标题，左到右。
    pub fn card_titles(&self) -> Vec<String> {
        self.cards.iter().map(Card::title).collect()
    }

    /// 当前卡片视图，左到右。
    pub fn cards(&self) -> &[Card] {
        &self.cards
    }

    /// 单击那一刻吊栏上显示的卡片文件名（不含折叠在两侧的），左到右：
    /// 由核心的卡片条布局按当前滚动位置计算可见下标区间。吊栏收起时也按最后一次布局计算。
    pub fn visible_card_names(&self) -> Vec<String> {
        let bounds = self.scroll.contentView().bounds();
        let range =
            ShelfStripLayout::visible_range(self.cards.len(), bounds.size.width, bounds.origin.x);
        self.cards[range].iter().map(Card::title).collect()
    }

    /// 卡片中点落在可视区内的卡片标题（即“可见”的卡片），左到右。
    pub fn visible_card_titles(&self) -> Vec<String> {
        let bounds = self.scroll.contentView().bounds();
        self.cards
            .iter()
            .filter(|c| {
                let f = c.frame();
                let mid = f.origin.x + f.size.width / 2.0;
                mid >= bounds.origin.x && mid <= bounds.origin.x + bounds.size.width
            })
            .map(Card::title)
            .collect()
    }

    /// 折叠提示文案与是否隐藏：(更早, 更新)。
    pub fn fold_labels(&self) -> ((String, bool), (String, bool)) {
        (
            (
                self.older_label.stringValue().to_string(),
                self.older_label.isHidden(),
            ),
            (
                self.newer_label.stringValue().to_string(),
                self.newer_label.isHidden(),
            ),
        )
    }

    /// 空态文案与是否隐藏。
    pub fn empty_label(&self) -> (String, bool) {
        (
            self.empty_label.stringValue().to_string(),
            self.empty_label.isHidden(),
        )
    }

    /// “＋”添加按钮在吊栏画布中的位置与大小（e2e 用）。
    pub fn add_button_frame(&self) -> Rect {
        core_rect(self.add_button.frame())
    }

    /// 面板当前窗口位置。
    pub fn panel_frame(&self) -> Rect {
        core_rect(self.panel.frame())
    }

    /// 卡片条可视区在屏幕上的矩形。
    pub fn strip_screen_rect(&self) -> Rect {
        let in_window = self.scroll.convertRect_toView(self.scroll.bounds(), None);
        core_rect(self.panel.convertRectToScreen(in_window))
    }

    /// 卡片条当前滚动位置。
    pub fn scroll_offset(&self) -> f64 {
        self.scroll.contentView().bounds().origin.x
    }

    /// 卡片重建次数。
    pub fn rebuild_count(&self) -> usize {
        self.rebuilds
    }

    /// 面板窗口特性。
    pub fn panel_traits(&self) -> PanelTraits {
        let behavior = self.panel.collectionBehavior();
        PanelTraits {
            non_activating: self
                .panel
                .styleMask()
                .contains(NSWindowStyleMask::NonactivatingPanel),
            hides_on_deactivate: self.panel.hidesOnDeactivate(),
            joins_all_spaces: behavior.contains(NSWindowCollectionBehavior::CanJoinAllSpaces),
            full_screen_auxiliary: behavior
                .contains(NSWindowCollectionBehavior::FullScreenAuxiliary),
            level: self.panel.level(),
        }
    }
}

/// 事件泵钩子：吊栏可见时，按鼠标位置做边缘自动滚动，并每 2 秒按签名刷新卡片。
pub fn tick(app: &mut App) {
    if !app.shelf.is_visible() {
        return;
    }
    // 按着鼠标键（拖拽等）时不自动滚动。
    if NSEvent::pressedMouseButtons() == 0 {
        let mouse = NSEvent::mouseLocation();
        app.shelf.auto_scroll_toward(Point {
            x: mouse.x,
            y: mouse.y,
        });
    }
    if app.shelf.refresh_due() {
        match app.assistant.shelf_view() {
            Ok(view) => app.shelf.update(&view),
            // 读取失败时保留现有卡片，下个周期再试，不打断用户。
            Err(_) => app.shelf.touch_refresh(),
        }
    }
}
