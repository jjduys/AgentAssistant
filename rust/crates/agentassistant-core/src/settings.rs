//! 设置：快捷键模型、触发角、保留天数与 settings.json 持久化（任务单 08）。
//!
//! 占位：`SettingsState` 已接入门面 `Assistant` 的字段与打开流程；任务单 08 在本文件补全状态与规则，
//! 只需改 `open()` 的实现，不必改 `assistant/mod.rs`。

use crate::assistant::OpenContext;
use crate::error::CoreResult;

/// 设置：快捷键模型、触发角、保留天数与 settings.json 持久化的运行状态（占位）。
#[derive(Debug, Default)]
pub struct SettingsState {}

impl SettingsState {
    /// 打开时加载本功能的持久化数据。输入：数据根与系统接口。输出：状态或打开失败。
    pub(crate) fn open(_ctx: &OpenContext<'_>) -> CoreResult<Self> {
        Ok(Self::default())
    }
}
