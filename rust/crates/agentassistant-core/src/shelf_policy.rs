//! 吊栏策略：卡片条布局、触发角几何、吊栏位置、卡片视图模型、自动收起时钟（任务单 02/05）。
//!
//! 占位：`ShelfState` 已接入门面 `Assistant` 的字段与打开流程；任务单 02/05 在本文件补全状态与规则，
//! 只需改 `open()` 的实现，不必改 `assistant/mod.rs`。

use crate::assistant::OpenContext;
use crate::error::CoreResult;

/// 吊栏策略：卡片条布局、触发角几何、吊栏位置、卡片视图模型、自动收起时钟的运行状态（占位）。
#[derive(Debug, Default)]
pub struct ShelfState {}

impl ShelfState {
    /// 打开时加载本功能的持久化数据。输入：数据根与系统接口。输出：状态或打开失败。
    pub(crate) fn open(_ctx: &OpenContext<'_>) -> CoreResult<Self> {
        Ok(Self::default())
    }
}
