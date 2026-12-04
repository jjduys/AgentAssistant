//! 截图事件源：NSWorkspace 通知、工具栏窗口检测、定时扫描（任务单 09）。
//!
//! 职责：把系统事件翻译成核心门面的截图方法，业务规则全在核心：
//! - NSWorkspace 应用启动/激活通知，应用为系统截图工具时开始会话（通知回调只置标志，由事件泵消费）；
//! - 每 0.4 秒（隔离目录模式 0.1 秒）：CGWindowList 检测工具栏窗口（宽 400–1100、高 35–200）→
//!   `screenshot_toolbar_changed`；再 `screenshot_scan` 扫描；导入成功则展开吊栏；
//! - 不做全局按键监听（规格范围外）。
//!
//! 隔离目录模式（e2e）不安装通知也不查窗口，只做定时扫描，会话由测试直接经门面开始。

use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentassistant_core::screenshot::{SessionRequest, CAPTURE_APPLICATIONS};
#[cfg(feature = "e2e")]
use agentassistant_core::DataRoot;
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2_app_kit::{
    NSRunningApplication, NSWorkspace, NSWorkspaceApplicationKey,
    NSWorkspaceDidActivateApplicationNotification, NSWorkspaceDidLaunchApplicationNotification,
};
use objc2_core_graphics::{CGWindowListCopyWindowInfo, CGWindowListOption};
use objc2_foundation::{
    NSArray, NSDictionary, NSNotification, NSNumber, NSObjectProtocol, NSOperationQueue, NSString,
};

use crate::app::{actions, App};

/// 系统模式的扫描间隔。
const SYSTEM_SCAN_INTERVAL: Duration = Duration::from_millis(400);
/// 隔离目录模式的扫描间隔（让 e2e 不必久等）。
const ISOLATED_SCAN_INTERVAL: Duration = Duration::from_millis(100);

#[cfg(feature = "e2e")]
/// e2e 隔离模式下监视的截图目录（位于隔离数据根下、存储目录之外）。
pub fn e2e_watch_dir(root: &DataRoot) -> std::path::PathBuf {
    root.path().join("ScreenshotsIn")
}

/// 截图事件源的外壳状态。
pub struct ScreenshotSource {
    /// 是否使用系统事件（通知与工具栏检测）。
    system_events: bool,
    interval: Duration,
    last_scan: Option<Instant>,
    started: bool,
    /// 通知回调置位，事件泵消费：系统截图工具被启动或激活。
    activated: Arc<AtomicBool>,
    observers: Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
}

impl Default for ScreenshotSource {
    fn default() -> Self {
        Self::new(false)
    }
}

impl ScreenshotSource {
    /// 输入：是否使用系统事件（普通模式 true，e2e 隔离目录模式 false）。
    pub fn new(system_events: bool) -> Self {
        Self {
            system_events,
            interval: if system_events {
                SYSTEM_SCAN_INTERVAL
            } else {
                ISOLATED_SCAN_INTERVAL
            },
            last_scan: None,
            started: false,
            activated: Arc::new(AtomicBool::new(false)),
            observers: Vec::new(),
        }
    }

    /// 安装 NSWorkspace 应用启动/激活通知。
    fn install_observers(&mut self) {
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        let queue = NSOperationQueue::mainQueue();
        for name in [
            // SAFETY: 两个都是 AppKit 导出的常量字符串。
            unsafe { NSWorkspaceDidLaunchApplicationNotification },
            unsafe { NSWorkspaceDidActivateApplicationNotification },
        ] {
            let flag = self.activated.clone();
            let block = RcBlock::new(move |note: NonNull<NSNotification>| {
                // SAFETY: 回调期间通知指针有效。
                let note = unsafe { note.as_ref() };
                if is_capture_application(note) {
                    flag.store(true, Ordering::SeqCst);
                }
            });
            // SAFETY: 块签名与 `addObserverForName:object:queue:usingBlock:` 一致。
            let token = unsafe {
                center.addObserverForName_object_queue_usingBlock(
                    Some(name),
                    None,
                    Some(&queue),
                    &block,
                )
            };
            self.observers.push(token);
        }
    }
}

impl Drop for ScreenshotSource {
    fn drop(&mut self) {
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        for token in self.observers.drain(..) {
            // SAFETY: token 来自同一个通知中心的 addObserver 调用。
            unsafe { center.removeObserver(token.as_ref()) };
        }
    }
}

/// 通知里的应用是否为系统截图工具。
fn is_capture_application(note: &NSNotification) -> bool {
    let Some(info) = note.userInfo() else {
        return false;
    };
    // SAFETY: NSWorkspaceApplicationKey 是 AppKit 导出的常量字符串。
    let key = unsafe { NSWorkspaceApplicationKey };
    let Some(value) = info.objectForKey(key) else {
        return false;
    };
    let Some(app) = value.downcast_ref::<NSRunningApplication>() else {
        return false;
    };
    app.bundleIdentifier()
        .is_some_and(|id| CAPTURE_APPLICATIONS.contains(&id.to_string().as_str()))
}

/// 截图工具栏窗口当前是否在屏幕上：截图相关进程的屏上窗口，尺寸符合工具栏形状
/// （排除整屏遮罩与浮动缩略图）。
fn toolbar_visible() -> bool {
    let pids: Vec<i32> = NSWorkspace::sharedWorkspace()
        .runningApplications()
        .iter()
        .filter(|app| {
            app.bundleIdentifier()
                .is_some_and(|id| CAPTURE_APPLICATIONS.contains(&id.to_string().as_str()))
        })
        .map(|app| app.processIdentifier())
        .collect();
    if pids.is_empty() {
        return false;
    }
    let options =
        CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
    let Some(list) = CGWindowListCopyWindowInfo(options, 0) else {
        return false;
    };
    // SAFETY: CFArray 与 NSArray 免费桥接；元素是 CFDictionary（即 NSDictionary）。
    let windows: &NSArray<NSDictionary<NSString, AnyObject>> =
        unsafe { &*(&*list as *const _ as *const NSArray<NSDictionary<NSString, AnyObject>>) };
    let number = |dict: &NSDictionary<NSString, AnyObject>, key: &str| -> Option<f64> {
        let value = dict.objectForKey(&NSString::from_str(key))?;
        Some(value.downcast_ref::<NSNumber>()?.doubleValue())
    };
    windows.iter().any(|info| {
        let Some(pid) = number(&info, "kCGWindowOwnerPID") else {
            return false;
        };
        if !pids.contains(&(pid as i32)) {
            return false;
        }
        let Some(bounds) = info.objectForKey(&NSString::from_str("kCGWindowBounds")) else {
            return false;
        };
        let Some(bounds) = bounds.downcast_ref::<NSDictionary>() else {
            return false;
        };
        // SAFETY: 窗口 bounds 字典的键为字符串、值为数字。
        let bounds: &NSDictionary<NSString, AnyObject> = unsafe {
            &*(bounds as *const NSDictionary as *const NSDictionary<NSString, AnyObject>)
        };
        let (Some(w), Some(h)) = (number(bounds, "Width"), number(bounds, "Height")) else {
            return false;
        };
        (400.0..=1100.0).contains(&w) && (35.0..=200.0).contains(&h)
    })
}

/// 事件泵钩子：消费通知标志、检测工具栏、定时扫描；导入成功则展开吊栏。
pub fn tick(app: &mut App) {
    if app.screenshots.system_events && !app.screenshots.started {
        app.screenshots.started = true;
        app.screenshots.install_observers();
    }
    if app.screenshots.activated.swap(false, Ordering::SeqCst) {
        app.assistant
            .begin_screenshot_session(SessionRequest::default());
    }
    let due = app
        .screenshots
        .last_scan
        .is_none_or(|t| t.elapsed() >= app.screenshots.interval);
    if !due {
        return;
    }
    app.screenshots.last_scan = Some(Instant::now());
    if app.screenshots.system_events {
        app.assistant.screenshot_toolbar_changed(toolbar_visible());
    }
    if app.assistant.screenshot_scan().is_some() {
        actions::show_shelf(app);
    }
}
