//! 核心系统接口（`agentassistant_core::ports`）的 macOS 实现，每个接口一个同名文件。
//! 时钟用本地时区感知的 `LocalClock`（墙钟仍取标准库）。

mod clock;
mod command;
mod hotkey_probe;
mod image;
mod screenshot_env;
mod trash;

#[cfg(feature = "e2e")]
pub use command::e2e_power;

use std::rc::Rc;
use std::sync::Arc;

use agentassistant_core::ports::Clock;
use agentassistant_core::Ports;

/// 真实系统时钟（本地时区感知）。
pub fn local_clock() -> Arc<dyn Clock> {
    Arc::new(clock::LocalClock)
}

/// 真实系统接口（普通模式）。
pub fn system_ports() -> Ports {
    Ports {
        clock: local_clock(),
        trash: Arc::new(trash::FinderTrash),
        commands: Arc::new(command::ProcessCommands),
        images: Arc::new(image::AppKitImages),
        screenshots: Rc::new(screenshot_env::SystemScreenshotEnv::system()),
        hotkeys: Rc::new(hotkey_probe::GlobalHotkeyProbe),
    }
}

#[cfg(feature = "e2e")]
/// e2e 系统接口：在真实接口基础上把有系统副作用的换成内存实现
/// （命令执行绝不触达真实 pmset / osascript），时钟换成 e2e 可冻结、可推进的受控时钟。
/// 截图环境换成只监视 `screenshot_dir` 的隔离目录模式。
/// 输入：受控时钟（通常包着 [`local_clock`]）、截图监视目录。
pub fn e2e_ports(clock: Arc<dyn Clock>, screenshot_dir: std::path::PathBuf) -> Ports {
    Ports {
        clock,
        // 内存回收站：文件离开存储目录即可，不往真实废纸篓扔东西。
        trash: Arc::new(agentassistant_core::testing::MemoryTrash::default()),
        commands: Arc::new(command::e2e_power()),
        screenshots: Rc::new(screenshot_env::SystemScreenshotEnv::isolated(
            screenshot_dir,
        )),
        // 假的快捷键注册检查：e2e 保存设置时不去真实注册系统快捷键（默认快捷键可能正被其他应用占用）。
        hotkeys: Rc::new(agentassistant_core::testing::FakeHotkeyProbe::default()),
        ..system_ports()
    }
}
