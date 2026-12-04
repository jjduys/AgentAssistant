//! `--e2e-quit` 模式·经右键菜单真实退出（审查 N1）。
//!
//! 进程内只布置场景并触发：打开一个编辑窗口并留下未保存的改动，然后对右键菜单里
//! “退出 AgentAssistant”的原生 NSMenuItem 调用 `performActionForItemAtIndex:`——与用户点选菜单项相同：
//! muda 的 target-action 发出菜单事件，事件泵 tick 在 App 借用内执行 `actions::quit`。
//! “是否真正退出”不在进程内下结论，由外层脚本（`scripts/e2e-quit.sh`）按退出码、耗时、
//! 标记行与磁盘上的文件内容判定。
//!
//! 进程内的输出约定（外层脚本据此判定）：
//! - [`TRIGGERED`]：即将触发菜单项；
//! - [`WILL_TERMINATE`]：收到 `NSApplicationWillTerminateNotification`（AppKit 已决定退出）；
//! - 触发后 [`GRACE`] 秒仍在运行：打印 `AgentAssistantRS e2e-quit: FAIL: …` 并以 1 退出；
//! - 卡死在 `terminate:` 里：由 [`WATCHDOG`] 看门狗以 1 退出。

use std::process::ExitCode;
use std::ptr::NonNull;
use std::time::Duration;

use agentassistant_core::DataRoot;
use block2::RcBlock;
use objc2_app_kit::NSApplicationWillTerminateNotification;
use objc2_foundation::{NSNotification, NSNotificationCenter, NSString};

use super::{assemble, E2e, E2eResult};
use crate::app;
use crate::editor;

/// 本模式的整体看门狗（比整套 e2e 短，卡死时尽快以失败结束）。
pub const WATCHDOG: Duration = Duration::from_secs(20);
/// 触发菜单项后等待真实退出的时长（秒）；超过即判失败。
const GRACE: f64 = 10.0;
/// 右键菜单里退出项的标题（NSMenuItem 标题，不含快捷键）。
const QUIT_TITLE: &str = "退出 AgentAssistant";
/// 编辑窗口打开的文件与留下的未保存改动（外层脚本检查它已落盘）。
const FILE: &str = "menu-quit.txt";
const EDITED: &str = "经菜单退出前的改动";
/// 输出标记。
const TRIGGERED: &str = "e2e-quit: 触发右键菜单项“退出 AgentAssistant”";
const WILL_TERMINATE: &str = "e2e-quit: 收到 NSApplicationWillTerminateNotification";

/// 入口。输入：外层脚本提供的隔离数据根。输出：只在未能退出时返回失败退出码；
/// 退出成功时进程由 AppKit 的 `terminate:` 结束（退出码 0），不会返回。
pub fn main(root: DataRoot) -> ExitCode {
    let reason = match assemble(root) {
        Ok((ctx, _observer)) => {
            let reason = match prepare_and_trigger(&ctx) {
                Ok(()) => {
                    ctx.spin(GRACE);
                    format!("经右键菜单请求退出后 {GRACE} 秒仍未退出")
                }
                Err(reason) => reason,
            };
            app::uninstall();
            reason
        }
        Err(reason) => reason,
    };
    println!("AgentAssistantRS e2e-quit: FAIL: {reason}");
    ExitCode::FAILURE
}

/// 布置未保存改动的编辑窗口，登记“将要退出”观察者，然后触发退出菜单项。
fn prepare_and_trigger(e: &E2e) -> E2eResult {
    super::ensure!(
        e.wait_until(5.0, |app| !app.assistant.sleep_is_working()),
        "永不睡眠读取应已结束（否则退出保护会取消退出）"
    );
    e.seed_file(FILE, "原文")?;
    e.app(|app| editor::open_file(app, FILE));
    super::ensure!(
        e.wait_until(2.0, |app| app.editors.has_window(FILE)),
        "应打开 {FILE} 的编辑窗口"
    );
    let view = e
        .app(|app| app.editors.text_view(FILE))
        .ok_or(format!("{FILE} 应有文本窗口"))?;
    view.setString(&NSString::from_str(EDITED));
    view.didChangeText();

    // 观察者在进程退出前一直有效（不注销：退出后进程即结束）。
    let block = RcBlock::new(|_: NonNull<NSNotification>| println!("{WILL_TERMINATE}"));
    // SAFETY: 通知名是 AppKit 导出的常量；回调在主线程执行，只打印一行。
    let token = unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(NSApplicationWillTerminateNotification),
            None,
            None,
            &block,
        )
    };
    std::mem::forget(token);

    println!("{TRIGGERED}");
    click_quit_item(e)
}

/// 点选右键菜单“退出 AgentAssistant”：重建菜单后对该原生 NSMenuItem 执行动作——与用户点选相同，
/// NSMenu 把动作发给该项的 target（muda），muda 发出菜单事件，下一次事件泵 tick 执行 `actions::quit`。
/// 只触发、不推进事件循环。必须在 `e.app` 闭包之外调用。
pub(super) fn click_quit_item(e: &E2e) -> E2eResult {
    e.app(|app| app.refresh_menu());
    let menu = e.app(|app| app.menu.ns_menu());
    let index = menu.indexOfItemWithTitle(&NSString::from_str(QUIT_TITLE));
    super::ensure!(index >= 0, "右键菜单里应有“{QUIT_TITLE}”");
    menu.performActionForItemAtIndex(index);
    Ok(())
}
