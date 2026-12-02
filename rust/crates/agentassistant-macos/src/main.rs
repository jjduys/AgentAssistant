//! AgentAssistantRS：macOS 菜单栏应用的外壳入口。
//!
//! 外壳只做三件事：把 AppKit 事件翻译成核心动作、把核心结果画到界面上、实现核心定义的系统接口。
//! 模块地图与“新功能加在哪里”见 `rust/docs/architecture.md`。

mod app;
mod dialogs;
mod e2e;
mod hotkeys;
mod launch;
mod menu;
mod ports;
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
    if opts.e2e {
        e2e::main(opts)
    } else {
        app::run(opts)
    }
}
