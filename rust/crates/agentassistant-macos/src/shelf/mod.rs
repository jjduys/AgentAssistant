//! 吊栏面板：非激活 NSPanel（无边框、透明、floating 层级、所有空间、全屏辅助、不随失活隐藏），
//! 展开时 `orderFrontRegardless`，不抢当前应用焦点（用户故事 10、11）。
//!
//! 任务单 01：位置按默认触发角（左上角）计算，卡片为最简文件名卡片、不滚动。
//! 任务单 02 改为按核心吊栏策略计算位置、卡片条布局与折叠；03 接粘贴/拖入；04 接卡片点击/拖出/移出；
//! 05 接触发角、自动收起与外部点击。卡片视图在 `card.rs`。

mod card;

use objc2::rc::Retained;
use objc2::{define_class, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSColor, NSFloatingWindowLevel, NSPanel, NSScreen, NSView,
    NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use card::Card;

/// 吊栏高度（点），见行为清单 `Settings.swift:34-49`。
const SHELF_HEIGHT: f64 = 84.0;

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

/// 吊栏：面板 + 当前卡片。
pub struct Shelf {
    mtm: MainThreadMarker,
    panel: Retained<ShelfPanel>,
    content: Retained<NSView>,
    cards: Vec<Card>,
}

impl Shelf {
    /// 创建（不显示）吊栏面板。
    pub fn new(mtm: MainThreadMarker) -> Self {
        let frame = default_frame(mtm);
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

        let content = NSView::initWithFrame(
            mtm.alloc::<NSView>(),
            NSRect::new(NSPoint::ZERO, frame.size),
        );
        panel.setContentView(Some(&content));
        Self {
            mtm,
            panel,
            content,
            cards: Vec::new(),
        }
    }

    /// 吊栏是否可见。
    pub fn is_visible(&self) -> bool {
        self.panel.isVisible()
    }

    /// 以给定文件名重建卡片并展开（不激活本应用）。
    pub fn show(&mut self, names: &[String]) {
        let frame = default_frame(self.mtm);
        self.panel.setFrame_display(frame, false);
        self.content
            .setFrame(NSRect::new(NSPoint::ZERO, frame.size));
        self.rebuild_cards(names);
        self.panel.orderFrontRegardless();
    }

    /// 收起吊栏。
    pub fn hide(&mut self) {
        self.panel.orderOut(None);
    }

    /// 当前卡片标题，左到右（e2e 用，读取真实视图里的文字）。
    pub fn card_titles(&self) -> Vec<String> {
        self.cards.iter().map(Card::title).collect()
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

    fn rebuild_cards(&mut self, names: &[String]) {
        for card in self.cards.drain(..) {
            card.view().removeFromSuperview();
        }
        for (index, name) in names.iter().enumerate() {
            let card = Card::new(self.mtm, name, index);
            self.content.addSubview(card.view());
            self.cards.push(card);
        }
    }
}

/// 默认（左上角触发角）吊栏位置：x=可见区 minX+10，宽=可见区宽−20，高 84，y=可见区 maxY−88。
/// 任务单 02 改为调用核心吊栏策略。
fn default_frame(mtm: MainThreadMarker) -> NSRect {
    let visible = NSScreen::mainScreen(mtm)
        .map(|screen| screen.visibleFrame())
        .unwrap_or(NSRect::new(NSPoint::ZERO, NSSize::new(1280.0, 800.0)));
    NSRect::new(
        NSPoint::new(
            visible.origin.x + 10.0,
            visible.origin.y + visible.size.height - 88.0,
        ),
        NSSize::new(visible.size.width - 20.0, SHELF_HEIGHT),
    )
}
