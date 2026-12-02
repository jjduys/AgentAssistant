//! 卡片视图：任务单 01 为最简卡片（圆角底板 + 居中文件名）。
//! 任务单 02 补访问时间、摘录/缩略图、剪贴板历史样式；04 改为可点击、可拖出、带 × 的自定义 NSView。

use objc2::rc::Retained;
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSBox, NSBoxType, NSColor, NSLineBreakMode, NSTextAlignment, NSTextField, NSTitlePosition,
    NSView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

/// 卡片尺寸与间距（行为清单 `Shelf.swift:19-31`、`:215`）。
const CARD_WIDTH: f64 = 112.0;
const CARD_HEIGHT: f64 = 76.0;
const CARD_PITCH: f64 = 136.0;
const STRIP_INSET: f64 = 8.0;

/// 一张卡片：底板视图与文件名标签。
pub struct Card {
    container: Retained<NSBox>,
    label: Retained<NSTextField>,
}

impl Card {
    /// 输入：文件名与在条带中的序号（左旧右新）。输出：已布局的卡片（尚未加入父视图）。
    pub fn new(mtm: MainThreadMarker, name: &str, index: usize) -> Self {
        let frame = NSRect::new(
            NSPoint::new(STRIP_INSET + index as f64 * CARD_PITCH, 4.0),
            NSSize::new(CARD_WIDTH, CARD_HEIGHT),
        );
        let container = NSBox::initWithFrame(mtm.alloc::<NSBox>(), frame);
        container.setBoxType(NSBoxType::Custom);
        container.setTitlePosition(NSTitlePosition::NoTitle);
        container.setCornerRadius(10.0);
        container.setBorderWidth(1.0);
        container.setBorderColor(&NSColor::separatorColor());
        container.setFillColor(&NSColor::windowBackgroundColor());

        let label = NSTextField::labelWithString(&NSString::from_str(name), mtm);
        label.setAlignment(NSTextAlignment::Center);
        label.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
        label.setFrame(NSRect::new(
            NSPoint::new(6.0, (CARD_HEIGHT - 20.0) / 2.0),
            NSSize::new(CARD_WIDTH - 12.0, 20.0),
        ));
        container.addSubview(&label);
        Self { container, label }
    }

    /// 卡片根视图。
    pub fn view(&self) -> &NSView {
        &self.container
    }

    /// 标签上显示的文件名。
    pub fn title(&self) -> String {
        self.label.stringValue().to_string()
    }
}
