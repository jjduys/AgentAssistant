//! 门面·触发角与自动收起（任务单 05）。
//!
//! 外壳每 100 毫秒采样一次鼠标，把“事实”（指针位置、各屏 frame、吊栏窗口位置、鼠标键是否按下、
//! 是否被阻止触发）交给 [`Assistant::sample_pointer`]，核心返回此刻应做的事：展开、收起或不动。
//! 触发规则与自动收起时钟全部在核心，外壳只负责取事实与执行结果。

use super::Assistant;
use crate::shelf_policy::{Point, Rect};

/// 一次采样的输入。
#[derive(Debug, Clone)]
pub struct PointerSample {
    /// 指针的屏幕坐标。
    pub pointer: Point,
    /// 全部屏幕的完整 frame（多屏、可含负坐标）。
    pub screens: Vec<Rect>,
    /// 吊栏窗口当前位置；吊栏未显示时为 `None`。
    pub shelf_frame: Option<Rect>,
    /// 是否有鼠标键按下。
    pub mouse_down: bool,
    /// 是否阻止触发角展开：菜单打开、模态窗口、设置窗口可见等。
    pub trigger_blocked: bool,
    /// 是否暂停自动收起：“＋”菜单弹出期间。
    pub dismissal_paused: bool,
}

/// 采样的结果：外壳据此展开或收起吊栏。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShelfSignal {
    /// 无事发生。
    None,
    /// 展开吊栏；`screen` 为触发的屏幕在 `screens` 中的下标（吊栏贴在该屏幕）。
    Show { screen: usize },
    /// 收起吊栏（离开 3 秒后自动收起）。
    Hide,
}

impl Assistant {
    /// 指针是否在所选触发角内；返回所在屏幕下标（任一屏幕均可）。
    pub fn trigger_screen(&self, pointer: Point, screens: &[Rect]) -> Option<usize> {
        let corner = self.shelf.trigger_corner;
        screens
            .iter()
            .position(|frame| corner.contains(pointer, *frame))
    }

    /// 通知核心：拖拽开始或结束（吊栏内拖入、卡片拖出期间为 true）。拖拽中不自动收起。
    pub fn set_dragging(&mut self, dragging: bool) {
        self.shelf.dragging = dragging;
    }

    /// 处理一次采样（外壳每 100 毫秒调用一次）。
    ///
    /// - 吊栏未显示：指针“从外部进入”所选触发角，且未被阻止、无鼠标键按下时返回 `Show`；
    /// - 吊栏已显示：指针在“吊栏窗口 ∪ 触发角”内或拖拽中保持；离开满 3 秒返回 `Hide`；
    ///   “＋”菜单弹出期间暂停并清零倒计时；没有鼠标键按下时视为拖拽已结束。
    pub fn sample_pointer(&mut self, sample: &PointerSample) -> ShelfSignal {
        let corner_screen = self.trigger_screen(sample.pointer, &sample.screens);
        let in_corner = corner_screen.is_some();
        let entered = in_corner && !self.shelf.pointer_was_in_corner;
        self.shelf.pointer_was_in_corner = in_corner;

        let Some(shelf_frame) = sample.shelf_frame else {
            self.shelf.dismissal.reset();
            self.shelf.dragging = false;
            return match corner_screen {
                Some(screen) if entered && !sample.trigger_blocked && !sample.mouse_down => {
                    ShelfSignal::Show { screen }
                }
                _ => ShelfSignal::None,
            };
        };

        if sample.dismissal_paused {
            self.shelf.dismissal.reset();
            return ShelfSignal::None;
        }
        if self.shelf.dragging && !sample.mouse_down {
            self.shelf.dragging = false;
        }
        let now = self.ports.clock.now();
        let inside = shelf_frame.contains(sample.pointer) || in_corner;
        self.shelf
            .dismissal
            .update(inside, self.shelf.dragging, now);
        if self.shelf.dismissal.should_dismiss(now) {
            self.shelf.dismissal.reset();
            self.shelf.dragging = false;
            ShelfSignal::Hide
        } else {
            ShelfSignal::None
        }
    }
}
