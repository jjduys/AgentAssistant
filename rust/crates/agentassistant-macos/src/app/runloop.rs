//! 主线程事件泵：0.1 秒重复 NSTimer（common 模式），依次调用 [`TICK_HOOKS`]（原型验证过的做法）。
//!
//! 托盘点击走同步回调（见 `tray.rs`），这里只兜底处理回调重入时排队的事件；
//! 菜单项与全局快捷键事件在这里轮询。后台线程结果（任务单 06）也在这里取。
//! 加周期性工作：写一个 `fn(&mut App)`，在 [`TICK_HOOKS`] 末尾追加一行。

use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol};
use objc2::{define_class, msg_send, sel, MainThreadMarker, MainThreadOnly};
use objc2_foundation::{NSRunLoop, NSRunLoopCommonModes, NSTimer};

use super::{with_app, App};

/// 事件泵间隔（秒）。
pub const TICK_INTERVAL: f64 = 0.1;

/// 每次定时器触发时按顺序执行的钩子。
const TICK_HOOKS: &[fn(&mut App)] = &[
    crate::tray::pump_events,
    crate::menu::pump_events,
    crate::hotkeys::pump_events,
    crate::shelf::tick,
    crate::sleep_menu::tick,
    crate::editor::tick,
    crate::add_files::tick,
    crate::trigger::tick,
    crate::clipboard_monitor::tick,
    crate::screenshot_source::tick,
    crate::settings_window::tick,
];

define_class!(
    /// NSTimer 的目标对象：把 `tick:` 转成对 App 的一次事件泵。
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "AgentAssistantRSTicker"]
    struct TickTarget;

    impl TickTarget {
        #[unsafe(method(tick:))]
        fn tick(&self, _timer: &NSTimer) {
            // 正被占用（重入）时跳过本次，下个周期再处理。
            with_app(|app| {
                for hook in TICK_HOOKS {
                    hook(app);
                }
            });
            // App 已释放：执行被占用时延后的保护性操作（退出重检、窗口关闭重试）。
            super::run_deferred();
        }
    }

    unsafe impl NSObjectProtocol for TickTarget {}
);

/// 运行中的定时器。
pub struct Ticker {
    timer: Retained<NSTimer>,
    _target: Retained<TickTarget>,
}

impl Ticker {
    /// 在当前运行循环的 common 模式上启动定时器（与 Swift 原版 `.common` 一致）：
    /// 模态面板、菜单跟踪等非默认模式下 tick 照常触发。
    pub fn start(mtm: MainThreadMarker) -> Self {
        let target: Retained<TickTarget> = unsafe { msg_send![mtm.alloc::<TickTarget>(), init] };
        // SAFETY: target 实现了 `tick:`，签名为 `-(void)tick:(NSTimer *)`；
        // `NSRunLoopCommonModes` 是 Foundation 导出的常量。
        let timer = unsafe {
            let timer = NSTimer::timerWithTimeInterval_target_selector_userInfo_repeats(
                TICK_INTERVAL,
                &target,
                sel!(tick:),
                None,
                true,
            );
            NSRunLoop::currentRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes);
            timer
        };
        Self {
            timer,
            _target: target,
        }
    }

    /// 停止定时器。
    pub fn stop(self) {
        self.timer.invalidate();
    }
}
