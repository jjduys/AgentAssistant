//! 核心系统接口（`agentassistant_core::ports`）的 macOS 实现，每个接口一个同名文件。
//! 时钟直接用核心的 `SystemClock`（纯标准库）。

mod command;
mod hotkey_probe;
mod image;
mod screenshot_env;
mod trash;

pub use command::e2e_power;

use std::rc::Rc;
use std::sync::Arc;

use agentassistant_core::ports::clock::SystemClock;
use agentassistant_core::Ports;

/// 真实系统接口（普通模式）。
pub fn system_ports() -> Ports {
    Ports {
        clock: Arc::new(SystemClock),
        trash: Arc::new(trash::FinderTrash),
        commands: Arc::new(command::ProcessCommands),
        images: Arc::new(image::AppKitImages),
        screenshots: Rc::new(screenshot_env::SystemScreenshotEnv),
        hotkeys: Rc::new(hotkey_probe::GlobalHotkeyProbe),
    }
}

/// e2e 系统接口：在真实接口基础上把有系统副作用的换成内存实现
/// （命令执行绝不触达真实 pmset / osascript）。
pub fn e2e_ports() -> Ports {
    Ports {
        // 内存回收站：文件离开存储目录即可，不往真实废纸篓扔东西。
        trash: Arc::new(agentassistant_core::testing::MemoryTrash::default()),
        commands: Arc::new(command::e2e_power()),
        ..system_ports()
    }
}
