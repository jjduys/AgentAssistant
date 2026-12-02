//! 假快捷键注册检查（占位，任务单 08 补全）。

use crate::ports::HotkeyProbe;

/// 假快捷键注册检查。
#[derive(Debug, Default)]
pub struct FakeHotkeyProbe {}

impl HotkeyProbe for FakeHotkeyProbe {}
