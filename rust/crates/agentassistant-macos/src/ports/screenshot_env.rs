//! 截图环境接口的 macOS 实现（任务单 09：CFPreferences、getxattr、lstat、目录列表）。

use agentassistant_core::ports::ScreenshotEnvironment;

/// 系统截图环境。
pub struct SystemScreenshotEnv;

impl ScreenshotEnvironment for SystemScreenshotEnv {}
