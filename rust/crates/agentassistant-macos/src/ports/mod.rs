//! 核心系统接口（`agentassistant_core::ports`）的 macOS 实现，每个接口一个同名文件。
//! 时钟用本地时区感知的 `LocalClock`（墙钟仍取标准库）。

mod clock;
mod command;
mod hotkey_probe;
mod image;
mod screenshot_env;
mod trash;

pub use command::e2e_power;

use std::rc::Rc;
use std::sync::Arc;

use agentassistant_core::Ports;

/// 真实系统接口（普通模式）。
pub fn system_ports() -> Ports {
    Ports {
        clock: Arc::new(clock::LocalClock),
        trash: Arc::new(trash::FinderTrash),
        commands: Arc::new(command::ProcessCommands),
        images: Arc::new(image::AppKitImages),
        screenshots: Rc::new(screenshot_env::SystemScreenshotEnv::system()),
        hotkeys: Rc::new(hotkey_probe::GlobalHotkeyProbe),
    }
}

/// e2e 系统接口：在真实接口基础上把有系统副作用的换成内存实现
/// （命令执行绝不触达真实 pmset / osascript）。
/// 截图环境换成只监视 `screenshot_dir` 的隔离目录模式。
pub fn e2e_ports(screenshot_dir: std::path::PathBuf) -> Ports {
    Ports {
        commands: Arc::new(command::e2e_power()),
        screenshots: Rc::new(screenshot_env::SystemScreenshotEnv::isolated(
            screenshot_dir,
        )),
        ..system_ports()
    }
}
