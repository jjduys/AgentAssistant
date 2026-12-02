//! 系统接口（ports）：核心需要、但只能由平台外壳提供的能力（ADR 0003）。
//!
//! 放置约定：
//! - 每个接口一个文件（本目录），trait 由核心定义，签名归属对应任务单，可按需调整；
//! - macOS 真实实现放在外壳 `agentassistant-macos/src/ports/<同名>.rs`；
//! - 测试用假实现放在本 crate 的 `testing/<同名>.rs`（`testing` 特性）。
//!
//! 线程约定：会被搬到后台线程的接口（时钟、回收站、命令执行、图片）要求 `Send + Sync` 并用 `Arc`；
//! 只在主线程使用的接口（截图环境、快捷键注册检查）用 `Rc`，便于外壳直接包住 AppKit 对象。

pub mod clock;
pub mod command;
pub mod hotkey_probe;
pub mod image;
pub mod screenshot_env;
pub mod trash;

use std::rc::Rc;
use std::sync::Arc;

pub use clock::Clock;
pub use command::{CommandOutput, CommandRunner};
pub use hotkey_probe::HotkeyProbe;
pub use image::ImageProbe;
pub use screenshot_env::{ClipboardSnapshot, ScreenshotEnvironment, ScreenshotFileInfo};
pub use trash::Trash;

/// 注入核心的全部系统接口。外壳用真实实现构造，测试用 `testing::fake_ports()`。
#[derive(Clone)]
pub struct Ports {
    /// 当前时间（任务单 02 起用于访问记录与 3 天窗口）。
    pub clock: Arc<dyn Clock>,
    /// 回收站（任务单 04 移出）。
    pub trash: Arc<dyn Trash>,
    /// 外部命令执行（任务单 06 永不睡眠：pmset / osascript）。
    pub commands: Arc<dyn CommandRunner>,
    /// 图片解码探测（任务单 09 截图接收）。
    pub images: Arc<dyn ImageProbe>,
    /// 截图环境（任务单 09）。
    pub screenshots: Rc<dyn ScreenshotEnvironment>,
    /// 快捷键注册检查（任务单 08 保存设置前试注册）。
    pub hotkeys: Rc<dyn HotkeyProbe>,
}
