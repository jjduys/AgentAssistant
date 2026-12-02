//! 快捷键注册检查接口的 macOS 实现（任务单 08：用 global-hotkey 试注册再注销）。

use agentassistant_core::ports::HotkeyProbe;

/// 以试注册判断快捷键是否可用。
pub struct GlobalHotkeyProbe;

impl HotkeyProbe for GlobalHotkeyProbe {}
