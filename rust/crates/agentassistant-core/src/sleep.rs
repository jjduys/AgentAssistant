//! 永不睡眠：pmset 解析与切换控制器状态机（任务单 06）。
//!
//! 占位：`SleepController` 已接入门面 `Assistant` 的字段与打开流程；任务单 06 在本文件补全状态与规则，
//! 只需改 `open()` 的实现，不必改 `assistant/mod.rs`。

use crate::assistant::OpenContext;
use crate::error::CoreResult;

/// 永不睡眠：pmset 解析与切换控制器状态机的运行状态（占位）。
#[derive(Debug, Default)]
pub struct SleepController {}

impl SleepController {
    /// 打开时加载本功能的持久化数据。输入：数据根与系统接口。输出：状态或打开失败。
    pub(crate) fn open(_ctx: &OpenContext<'_>) -> CoreResult<Self> {
        Ok(Self::default())
    }
}
