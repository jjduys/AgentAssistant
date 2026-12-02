//! 截图接收：截图会话状态机与截图账本（任务单 09）。
//!
//! 占位：`ScreenshotReceiver` 已接入门面 `Assistant` 的字段与打开流程；任务单 09 在本文件补全状态与规则，
//! 只需改 `open()` 的实现，不必改 `assistant/mod.rs`。

use crate::assistant::OpenContext;
use crate::error::CoreResult;

/// 截图接收：截图会话状态机与截图账本的运行状态（占位）。
#[derive(Debug, Default)]
pub struct ScreenshotReceiver {}

impl ScreenshotReceiver {
    /// 打开时加载本功能的持久化数据。输入：数据根与系统接口。输出：状态或打开失败。
    pub(crate) fn open(_ctx: &OpenContext<'_>) -> CoreResult<Self> {
        Ok(Self::default())
    }
}
