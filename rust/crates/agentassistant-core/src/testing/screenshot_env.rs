//! 内存截图环境（占位，任务单 09 补全）。

use crate::ports::ScreenshotEnvironment;

/// 内存截图环境。
#[derive(Debug, Default)]
pub struct MemoryScreenshotEnv {}

impl ScreenshotEnvironment for MemoryScreenshotEnv {}
