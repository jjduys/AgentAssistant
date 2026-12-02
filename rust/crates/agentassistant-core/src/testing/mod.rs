//! 测试支撑（`testing` 特性）：假系统接口与临时目录。
//!
//! 供本 crate 的集成测试（`tests/*.rs`）和外壳 `--e2e` 使用。每个假实现一个文件，
//! 与 `ports/` 同名，归属同一任务单；任务单可在自己的文件里扩充可控行为。

pub mod clock;
pub mod command;
pub mod hotkey_probe;
pub mod image;
pub mod screenshot_env;
pub mod temp_dir;
pub mod trash;

use std::rc::Rc;
use std::sync::Arc;

use crate::ports::Ports;

pub use clock::{ControlledClock, FakeClock};
pub use command::{MemoryPmset, ScriptedCommands};
pub use hotkey_probe::FakeHotkeyProbe;
pub use image::FakeImages;
pub use screenshot_env::MemoryScreenshotEnv;
pub use temp_dir::TempDir;
pub use trash::MemoryTrash;

/// 全部用假实现组装的系统接口。需要操纵某个假实现时，自己构造它并替换对应字段。
pub fn fake_ports() -> Ports {
    Ports {
        clock: Arc::new(FakeClock::default()),
        trash: Arc::new(MemoryTrash::default()),
        commands: Arc::new(ScriptedCommands::default()),
        images: Arc::new(FakeImages::default()),
        screenshots: Rc::new(MemoryScreenshotEnv::default()),
        hotkeys: Rc::new(FakeHotkeyProbe::default()),
    }
}
