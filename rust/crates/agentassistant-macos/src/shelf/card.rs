//! 卡片视图：圆角底板 + 文本摘录或图片缩略图 + 文件名与访问时间；剪贴板历史卡片橙色边框并带角标。
//! 数据全部来自核心的 [`ShelfCard`] 视图模型（任务单 02）；任务单 04 改为可点击、可拖出、带 × 的自定义 NSView。

use std::time::UNIX_EPOCH;

use agentassistant_core::shelf_policy::{ShelfCard, ShelfStripLayout};
use objc2::rc::Retained;
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSAccessibility, NSBox, NSBoxType, NSColor, NSFont, NSFontWeightMedium, NSFontWeightRegular,
    NSImage, NSImageScaling, NSImageView, NSLineBreakMode, NSTextAlignment, NSTextField,
    NSTitlePosition, NSView,
};
use objc2_foundation::{
    NSDate, NSDateFormatter, NSDateFormatterStyle, NSPoint, NSRect, NSSize, NSString,
};

/// 一张卡片的视图集合。
pub struct Card {
    root: Retained<NSView>,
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
        let root = NSView::initWithFrame(
            mtm.alloc::<NSView>(),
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
