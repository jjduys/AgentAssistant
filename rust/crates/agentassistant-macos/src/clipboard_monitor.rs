//! 剪贴板监视：0.5 秒轮询 changeCount，取快照交给核心（任务单 07）。
//!
//! 占位：`ClipboardMonitor` 已作为 `App` 的字段接线；任务单 07 在本文件实现，必要时把它改成目录模块。

/// 剪贴板监视：0.5 秒轮询 changeCount，取快照交给核心的外壳状态（占位）。
#[derive(Default)]
pub struct ClipboardMonitor {}
