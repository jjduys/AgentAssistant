//! AgentAssistantRS：macOS 菜单栏应用的外壳入口。
//!
//! 外壳只做三件事：把 AppKit 事件翻译成核心动作、把核心结果画到界面上、实现核心定义的系统接口。
//! 模块地图与“新功能加在哪里”见 `rust/docs/architecture.md`。

// e2e 专用的观测接口（菜单标题、吊栏状态、编辑窗口句柄等）在正式构建里没有调用者；
// 带 `e2e` feature 的构建（验收的 clippy 用 --all-features）仍会检查真正的死代码。
#![cfg_attr(not(feature = "e2e"), allow(dead_code))]

mod app;
mod dialogs;
#[cfg(feature = "e2e")]
mod e2e;
mod hotkeys;
mod input_trace;
mod launch;
mod menu;
mod ports;
mod preview;
mod shelf;
mod tray;

// —— 功能模块占位（每个文件归属一张任务单，App 字段已预留）——
mod about;
mod add_files;
mod clipboard_monitor;
mod editor;
mod main_menu;
mod screenshot_source;
mod settings_window;
mod sleep_menu;
mod trigger;

use std::process::ExitCode;

use launch::LaunchOptions;

fn main() -> ExitCode {
    let opts = match LaunchOptions::parse(std::env::args_os().skip(1)) {
        Ok(opts) => opts,
        Err(message) => {
            eprintln!("AgentAssistantRS: {message}");
            return ExitCode::from(2);
        }
    };
    #[cfg(feature = "e2e")]
    if opts.e2e_hold_hotkey {
        return e2e::hold_hotkey_main();
    }
    #[cfg(feature = "e2e")]
    if opts.e2e {
        return e2e::main(opts);
    }
    app::run(opts)
}
