//! 永不睡眠菜单项与后台命令结果回收（任务单 06）。
//!
//! 职责：
//! - [`section`]：右键菜单顶部三项（状态行、开关、刷新）与前后分隔线，文案与可用状态取自核心门面；
//! - [`toggle`] / [`refresh`]：菜单动作。命令送到后台线程执行，结果经通道回到主线程；
//!   核心保证工作中忽略新请求，所以不会产生重叠命令；
//! - [`tick`]：事件泵钩子。首次运行即读取系统状态，之后每 5 秒与系统唤醒后同步，并回收后台结果。

use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::thread;

use agentassistant_core::sleep::{SleepJob, SleepOutcome};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{NSApplication, NSWorkspace, NSWorkspaceDidWakeNotification};
use objc2_foundation::{NSNotification, NSObjectProtocol};

use crate::app::{runloop::TICK_INTERVAL, App};
use crate::dialogs;
use crate::menu::MenuBuilder;

/// 周期同步间隔（秒）。
const SYNC_INTERVAL: f64 = 5.0;

/// 永不睡眠的外壳状态：后台结果通道、同步计时与唤醒观察者。
pub struct SleepMenu {
    started: bool,
    ticks: u32,
    sender: Sender<SleepOutcome>,
    receiver: Receiver<SleepOutcome>,
    /// 系统唤醒通知置位，事件泵里取走并刷新。
    woke: Arc<AtomicBool>,
    wake_observer: Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
    /// 菜单上次按它构建时的显示特征（状态行、开关标题、是否工作中），变了才重建菜单。
    shown: Option<(&'static str, &'static str, bool)>,
}

impl Default for SleepMenu {
    fn default() -> Self {
        let (sender, receiver) = channel();
        Self {
            started: false,
            ticks: 0,
            sender,
            receiver,
            woke: Arc::new(AtomicBool::new(false)),
            wake_observer: None,
            shown: None,
        }
    }
}

impl Drop for SleepMenu {
    fn drop(&mut self) {
        if let Some(observer) = self.wake_observer.take() {
            // SAFETY: observer 由同一个通知中心的 addObserverForName 返回。
            unsafe {
                NSWorkspace::sharedWorkspace()
                    .notificationCenter()
                    .removeObserver(observer.as_ref());
            }
        }
    }
}

impl SleepMenu {
    /// 订阅系统唤醒通知（只在首次事件泵时调用一次）。
    fn observe_wake(&mut self) {
        let flag = self.woke.clone();
        let block = RcBlock::new(move |_note: NonNull<NSNotification>| {
            flag.store(true, Ordering::SeqCst);
        });
        // SAFETY: 通知名是 AppKit 导出常量；block 只置位原子标志，可在任意线程执行。
        let observer = unsafe {
            NSWorkspace::sharedWorkspace()
                .notificationCenter()
                .addObserverForName_object_queue_usingBlock(
                    Some(NSWorkspaceDidWakeNotification),
                    None,
                    None,
                    &block,
                )
        };
        self.wake_observer = Some(observer);
    }
}

/// 菜单分区：状态行（禁用）、分隔线、开关、刷新状态、分隔线。
pub fn section(app: &App, menu: &mut MenuBuilder) {
    let assistant = &app.assistant;
    let idle = !assistant.sleep_is_working();
    menu.item(assistant.sleep_status_title(), false, noop);
    menu.separator();
    menu.item(assistant.sleep_toggle_title(), idle, toggle);
    menu.item("刷新状态", idle, refresh);
    menu.separator();
}

fn noop(_app: &mut App) {}

/// 菜单动作：开启/关闭永不睡眠。先激活应用，使系统授权框前置。
pub fn toggle(app: &mut App) {
    #[allow(deprecated)] // `activate()` 需要 macOS 14，最低支持 13
    NSApplication::sharedApplication(app.mtm).activateIgnoringOtherApps(true);
    let job = app.assistant.begin_sleep_toggle();
    spawn(app, job);
}

/// 菜单动作：刷新状态。
pub fn refresh(app: &mut App) {
    let job = app.assistant.begin_sleep_refresh();
    spawn(app, job);
}

/// 把任务送去后台线程执行，并立即按“工作中”重建菜单（两项禁用）。
fn spawn(app: &mut App, job: Option<SleepJob>) {
    let Some(job) = job else { return };
    let sender = app.sleep_menu.sender.clone();
    thread::spawn(move || {
        let _ = sender.send(job.run());
    });
    sync_menu(app);
}

/// 睡眠相关显示特征变了才重建右键菜单（避免无谓重建打扰正在展开的菜单）。
fn sync_menu(app: &mut App) {
    let a = &app.assistant;
    let current = (
        a.sleep_status_title(),
        a.sleep_toggle_title(),
        a.sleep_is_working(),
    );
    if app.sleep_menu.shown != Some(current) {
        app.sleep_menu.shown = Some(current);
        app.refresh_menu();
    }
}

/// 事件泵钩子：首次启动读取、5 秒周期同步、唤醒刷新、回收后台结果。
pub fn tick(app: &mut App) {
    if !app.sleep_menu.started {
        app.sleep_menu.started = true;
        app.sleep_menu.observe_wake();
        refresh(app);
    }
    app.sleep_menu.ticks += 1;
    let due = f64::from(app.sleep_menu.ticks) * TICK_INTERVAL >= SYNC_INTERVAL;
    let woke = app.sleep_menu.woke.swap(false, Ordering::SeqCst);
    if due || woke {
        app.sleep_menu.ticks = 0;
        refresh(app); // 工作中会被核心忽略
    }
    while let Ok(outcome) = app.sleep_menu.receiver.try_recv() {
        let error = app.assistant.finish_sleep(outcome);
        sync_menu(app);
        if let Some(message) = error {
            dialogs::show_error(app.mtm, &message);
        }
    }
}
