//! 吊栏策略：卡片条布局、触发角几何、吊栏位置、卡片视图模型与刷新签名（任务单 02）；
//! 自动收起时钟归任务单 05，在本文件追加。
//!
//! 几何一律使用核心自带的 [`Point`]/[`Rect`]，坐标约定与 AppKit 相同：原点在左下，y 向上。
//! 本模块不依赖任何平台类型，外壳负责把 NSRect/NSPoint 与之互转。

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use crate::assistant::OpenContext;
use crate::error::CoreResult;
use crate::store::{apple_seconds, MountedFile, Store};

// ───────────────────────────── 几何 ─────────────────────────────

/// 点。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// 矩形（原点在左下角）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    /// 左边界。
    pub fn min_x(&self) -> f64 {
        self.x
    }
    /// 右边界。
    pub fn max_x(&self) -> f64 {
        self.x + self.width
    }
    /// 下边界。
    pub fn min_y(&self) -> f64 {
        self.y
    }
    /// 上边界。
    pub fn max_y(&self) -> f64 {
        self.y + self.height
    }
    /// 点是否在矩形内（左/下边界含，右/上边界不含，与 AppKit `NSRect.contains` 一致）。
    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.min_x() && p.x < self.max_x() && p.y >= self.min_y() && p.y < self.max_y()
    }
    /// 另一个矩形是否完全落在本矩形内。
    pub fn contains_rect(&self, other: &Rect) -> bool {
        other.min_x() >= self.min_x()
            && other.max_x() <= self.max_x()
            && other.min_y() >= self.min_y()
            && other.max_y() <= self.max_y()
    }
}

// ─────────────────────────── 触发角 ───────────────────────────

/// 触发角的触发区边长（点）。
pub const TRIGGER_SIZE: f64 = 32.0;
/// 吊栏窗口高度（点）。
pub const SHELF_HEIGHT: f64 = 84.0;

/// 触发角：屏幕四角之一，同时决定吊栏贴在屏幕上缘还是下缘。默认左上角。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TriggerCorner {
    #[default]
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl TriggerCorner {
    /// 四个角，顺序与设置窗口下拉一致。
    pub const ALL: [TriggerCorner; 4] = [
        TriggerCorner::TopLeft,
        TriggerCorner::TopRight,
        TriggerCorner::BottomLeft,
        TriggerCorner::BottomRight,
    ];

    /// settings.json 里的原始值（与 Swift 版枚举 rawValue 一致）。
    pub fn raw_value(self) -> &'static str {
        match self {
            TriggerCorner::TopLeft => "topLeft",
            TriggerCorner::TopRight => "topRight",
            TriggerCorner::BottomLeft => "bottomLeft",
            TriggerCorner::BottomRight => "bottomRight",
        }
    }

    /// 由 settings.json 的原始值还原；未知值返回 `None`。
    pub fn from_raw_value(raw: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.raw_value() == raw)
    }

    /// 用户可见名称。
    pub fn title(self) -> &'static str {
        match self {
            TriggerCorner::TopLeft => "左上角",
            TriggerCorner::TopRight => "右上角",
            TriggerCorner::BottomLeft => "左下角",
            TriggerCorner::BottomRight => "右下角",
        }
    }

    /// 是否在屏幕上缘。
    pub fn is_top(self) -> bool {
        matches!(self, TriggerCorner::TopLeft | TriggerCorner::TopRight)
    }

    /// 指针是否进入所选角的 32×32 触发区。
    /// 输入：屏幕坐标下的指针位置与该屏幕的完整 frame（含负坐标的多屏布局）。
    pub fn contains(self, point: Point, frame: Rect) -> bool {
        let left = matches!(self, TriggerCorner::TopLeft | TriggerCorner::BottomLeft);
        let area = Rect {
            x: if left {
                frame.min_x()
            } else {
                frame.max_x() - TRIGGER_SIZE
            },
            y: if self.is_top() {
                frame.max_y() - TRIGGER_SIZE
            } else {
                frame.min_y()
            },
            width: TRIGGER_SIZE,
            height: TRIGGER_SIZE,
        };
        area.contains(point)
    }

    /// 吊栏窗口位置：x 为可见区左边界 +10，宽为可见区宽 −20，高 84；
    /// 上缘时 y 为可见区上边界 −88，下缘时 y 为可见区下边界 +4。
    /// 输入：吊栏所在屏幕的可见区（不含菜单栏与 Dock）。
    pub fn shelf_frame(self, visible: Rect) -> Rect {
        Rect {
            x: visible.min_x() + 10.0,
            y: if self.is_top() {
                visible.max_y() - 88.0
            } else {
                visible.min_y() + 4.0
            },
            width: visible.width - 20.0,
            height: SHELF_HEIGHT,
        }
    }
}

// ─────────────────────────── 卡片条布局 ───────────────────────────

/// 卡片条几何：左旧右新，最多同时显示 7 张，其余折叠在两侧。
pub struct ShelfStripLayout;

impl ShelfStripLayout {
    /// 卡片宽。
    pub const CARD_WIDTH: f64 = 112.0;
    /// 卡片高。
    pub const CARD_HEIGHT: f64 = 76.0;
    /// 卡片间距。
    pub const SPACING: f64 = 24.0;
    /// 卡片条两端内边距。
    pub const INSET: f64 = 8.0;
    /// 最多同时显示的卡片数。
    pub const MAX_VISIBLE: usize = 7;
    /// 折叠提示与卡片条两侧预留的宽度。
    pub const FOLD_GUTTER: f64 = 76.0;
    /// 吊栏右侧添加按钮预留（边距 12 + 按钮宽 28）。
    pub const ADD_BUTTON_RESERVE: f64 = 12.0 + 28.0;
    /// 鼠标边缘自动滚动：触发带宽度。
    pub const EDGE_ZONE: f64 = 40.0;
    /// 鼠标边缘自动滚动：每个周期的步长。
    pub const SCROLL_STEP: f64 = 34.0;

    /// 卡片间距加卡宽（相邻卡片左边界之差）。
    pub const PITCH: f64 = Self::CARD_WIDTH + Self::SPACING;

    /// 可显示的卡片数。输入：总卡片数与卡片条可用宽度。
    /// 输出：0 张时为 0，否则 `max(1, min(7, 总数, 放得下的张数))`。
    pub fn visible_count(total: usize, available_width: f64) -> usize {
        if total == 0 {
            return 0;
        }
        let fit = ((available_width - 2.0 * Self::INSET + Self::SPACING) / Self::PITCH).floor();
        let fit = if fit < 0.0 { 0 } else { fit as usize };
        fit.min(Self::MAX_VISIBLE).min(total).max(1)
    }

    /// n 张卡片占用的宽度；n ≤ 0 为 0。
    pub fn width(cards: usize) -> f64 {
        if cards == 0 {
            0.0
        } else {
            cards as f64 * Self::PITCH - Self::SPACING + 2.0 * Self::INSET
        }
    }

    /// 第 index 张卡片的左边界（卡片条内坐标）。
    pub fn card_x(index: usize) -> f64 {
        Self::INSET + index as f64 * Self::PITCH
    }

    /// 当前可见（不含折叠在两侧）的卡片下标区间，左旧右新。
    /// 输入：卡片总数、可视区宽度、可视区左边界在卡片条内的滚动位置。
    /// 输出：卡片中点落在 `[offset, offset + viewport]` 内的连续下标区间（与折叠计数同一规则）；没有卡片为空区间。
    pub fn visible_range(total: usize, viewport: f64, offset: f64) -> std::ops::Range<usize> {
        let mid = |i: usize| Self::card_x(i) + Self::CARD_WIDTH / 2.0;
        let visible = |i: &usize| (offset..=offset + viewport).contains(&mid(*i));
        let start = (0..total).find(visible).unwrap_or(total);
        let end = (start..total).find(|i| !visible(i)).unwrap_or(total);
        start..end
    }

    /// 展开时的初始滚动位置：贴住最右侧，让最新文件可见。
    pub fn newest_offset(total: usize, viewport: f64) -> f64 {
        (Self::width(total) - viewport).max(0.0)
    }

    /// 吊栏画布宽度对应的卡片条可用宽度：画布宽 − 两侧折叠预留 − 添加按钮预留。
    pub fn available_width(canvas_width: f64) -> f64 {
        canvas_width - Self::FOLD_GUTTER * 2.0 - Self::ADD_BUTTON_RESERVE
    }

    /// 鼠标在卡片条左/右边缘时的自动滚动目标位置。
    /// 输入：指针与卡片条在同一坐标系（屏幕）下的位置，卡片条的屏幕矩形，当前滚动位置，最大滚动位置。
    /// 输出：新的滚动位置；指针不在卡片条垂直范围内、或不在两端触发带内时保持不变。
    /// 左端（卡片条左侧预留区到其内 40 点）向更早滚，右端同理向更新滚，每次 34 点。
    pub fn auto_scroll_target(pointer: Point, strip: Rect, current: f64, max_offset: f64) -> f64 {
        if pointer.y < strip.min_y() || pointer.y > strip.max_y() {
            return current;
        }
        if pointer.x >= strip.min_x() - Self::FOLD_GUTTER
            && pointer.x <= strip.min_x() + Self::EDGE_ZONE
        {
            (current - Self::SCROLL_STEP).max(0.0)
        } else if pointer.x >= strip.max_x() - Self::EDGE_ZONE
            && pointer.x <= strip.max_x() + Self::FOLD_GUTTER
        {
            (current + Self::SCROLL_STEP).min(max_offset)
        } else {
            current
        }
    }
}

// ─────────────────────────── 卡片视图模型 ───────────────────────────

/// 文本摘录读取的字节数上限。
pub const EXCERPT_BYTES: usize = 1800;
/// 空吊栏文案。
pub const EMPTY_TEXT: &str = "拖入文件，或按 ⌘V 粘贴";

/// 一张卡片的视图模型。
#[derive(Debug, Clone, PartialEq)]
pub struct ShelfCard {
    /// 文件名（卡片标题）。
    pub name: String,
    /// 文件完整路径（外壳加载缩略图、拖出时用）。
    pub path: PathBuf,
    /// 访问时间（卡片上显示的时间，外壳按本地时区格式化）。
    pub last_accessed: SystemTime,
    /// 是否图片：显示缩略图而非摘录。
    pub is_image: bool,
    /// 是否剪贴板历史：橙色边框加角标。
    pub is_clipboard_history: bool,
    /// 文本摘录：非图片文件开头 1800 字节按 UTF-8 解码（非法序列替换为 U+FFFD）；图片为空。
    pub excerpt: String,
    /// 悬停提示。
    pub tooltip: String,
    /// 无障碍标签。
    pub accessibility_label: String,
}

/// 吊栏当前应显示的内容：近期文件卡片，左旧右新。
#[derive(Debug, Clone, PartialEq)]
pub struct ShelfView {
    /// 卡片列表，左旧右新。空列表时外壳显示 [`EMPTY_TEXT`]。
    pub cards: Vec<ShelfCard>,
    /// 刷新签名：各卡片 `文件名:修改时间:访问时间`（Apple 参考日期秒）以 `|` 连接；
    /// 与上次相同则外壳不重建卡片。
    pub signature: String,
}

impl ShelfView {
    /// 由近期文件构建视图。输入：存储与近期文件列表（已是旧→新）。
    pub(crate) fn build(store: &Store, recent: &[MountedFile]) -> Self {
        let cards: Vec<ShelfCard> = recent
            .iter()
            .map(|file| {
                let is_image = file.is_image();
                let is_clip = file.is_clipboard_history();
                let excerpt = if is_image {
                    String::new()
                } else {
                    String::from_utf8_lossy(&store.read_head(&file.name, EXCERPT_BYTES))
                        .into_owned()
                };
                let title = if is_clip {
                    format!("{}（剪贴板历史，自动记录复制的文字）", file.name)
                } else {
                    file.name.clone()
                };
                ShelfCard {
                    name: file.name.clone(),
                    path: store.path_of(&file.name),
                    last_accessed: file.last_accessed,
                    is_image,
                    is_clipboard_history: is_clip,
                    excerpt,
                    tooltip: format!("{title}\n点击打开 · 拖动到其他软件 · × 移至废纸篓"),
                    accessibility_label: if is_clip {
                        format!("剪贴板历史 {}", file.name)
                    } else {
                        file.name.clone()
                    },
                }
            })
            .collect();
        let signature = recent
            .iter()
            .map(|f| {
                format!(
                    "{}:{}:{}",
                    f.name,
                    apple_seconds(f.modified),
                    apple_seconds(f.last_accessed)
                )
            })
            .collect::<Vec<_>>()
            .join("|");
        Self { cards, signature }
    }
}

// ─────────────────────────── 自动收起时钟 ───────────────────────────

/// 指针离开吊栏与触发角后自动收起的等待时长。
pub const DISMISS_DELAY: Duration = Duration::from_secs(3);

/// 自动收起时钟（纯逻辑，时间由调用方传入）：
/// 指针在区域内或正在拖拽 → 清空倒计时；离开且无倒计时 → 设定“现在 + 3 秒”；
/// 到达期限即应收起；重新进入取消倒计时；拖拽在外部结束后重新计时 3 秒。
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct DismissalClock {
    deadline: Option<SystemTime>,
}

impl DismissalClock {
    /// 记一次采样。输入：指针是否在“吊栏窗口 ∪ 触发角区域”内、是否正在拖拽、当前时间。
    pub fn update(&mut self, inside: bool, dragging: bool, now: SystemTime) {
        if inside || dragging {
            self.deadline = None;
        } else if self.deadline.is_none() {
            self.deadline = Some(now + DISMISS_DELAY);
        }
    }

    /// 当前时间是否已到收起期限。
    pub fn should_dismiss(&self, now: SystemTime) -> bool {
        self.deadline.is_some_and(|deadline| now >= deadline)
    }

    /// 清空倒计时（吊栏收起、弹出“＋”菜单等场合）。
    pub fn reset(&mut self) {
        self.deadline = None;
    }
}

// ─────────────────────────── 运行状态 ───────────────────────────

/// 吊栏策略的运行状态：当前触发角（任务单 08 接设置，05 接自动收起时钟）。
#[derive(Debug, Default)]
pub struct ShelfState {
    pub(crate) trigger_corner: TriggerCorner,
    /// 自动收起时钟（任务单 05）。
    pub(crate) dismissal: DismissalClock,
    /// 上一次采样时指针是否在触发角内（用于判定“从外部进入”）。
    pub(crate) pointer_was_in_corner: bool,
    /// 是否正在拖拽（吊栏内拖入、卡片拖出期间）。
    pub(crate) dragging: bool,
}

impl ShelfState {
    /// 打开时加载本功能的持久化数据。输入：数据根与系统接口。输出：状态或打开失败。
    pub(crate) fn open(_ctx: &OpenContext<'_>) -> CoreResult<Self> {
        Ok(Self::default())
    }
}
