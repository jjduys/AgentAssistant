//! 门面·剪贴板历史（任务单 07）。
//!
//! 外壳在剪贴板变化时取一份剪贴板快照交给 [`Assistant::observe_clipboard`]；启动及每 600 秒调用
//! [`Assistant::prune_clipboard_history`]；⌃⌥V 与菜单项先调 [`Assistant::ensure_clipboard_history_file`]
//! 再打开返回的文件。会改写展示文件的方法返回 `true`，外壳据此通知编辑窗口热重载、刷新吊栏。
//! 记录开关与保留天数先取默认（开、3 天），任务单 08 接入设置后经下面的 setter 下发。

use std::time::SystemTime;

use super::Assistant;
use crate::clipboard::{ClipboardEntry, ClipboardSnapshot};
use crate::error::CoreResult;

impl Assistant {
    /// 处理一份剪贴板快照：首个快照只当基线（启动时已有的内容不记录）；
    /// 忽略文件、隐藏/临时类型、空白与超 100 万字符。
    /// 输出：展示文件是否被写出（需要热重载与刷新吊栏）。
    pub fn observe_clipboard(&mut self, snapshot: &ClipboardSnapshot) -> CoreResult<bool> {
        let now = self.ports.clock.now();
        let clock = self.ports.clock.clone();
        let offset = move |secs: i64| clock.utc_offset_secs(unix_time(secs));
        self.clipboard
            .observe(&mut self.store, snapshot, now, &offset)
    }

    /// 清理超期和超过条数上限的记录。输出：展示文件是否被写出。
    pub fn prune_clipboard_history(&mut self) -> CoreResult<bool> {
        let now = self.ports.clock.now();
        let clock = self.ports.clock.clone();
        let offset = move |secs: i64| clock.utc_offset_secs(unix_time(secs));
        self.clipboard.prune(&mut self.store, now, &offset)
    }

    /// 确保展示文件存在（无记录时内容为“暂无记录。”，新生成时记录访问使其出现在吊栏）。
    /// 输出：托管文件名，外壳随后用打开文件流程打开它。
    pub fn ensure_clipboard_history_file(&mut self) -> CoreResult<String> {
        let now = self.ports.clock.now();
        let clock = self.ports.clock.clone();
        let offset = move |secs: i64| clock.utc_offset_secs(unix_time(secs));
        self.clipboard
            .ensure_file(&mut self.store, now, &offset)
            .map(str::to_string)
    }

    /// 清空隐藏记录（不删展示文件）。移出剪贴板历史卡片时由 `remove_file` 自动调用。
    pub fn clear_clipboard_history(&mut self) -> CoreResult<()> {
        self.clipboard.clear()
    }

    /// 当前记录，时间降序。
    pub fn clipboard_entries(&self) -> &[ClipboardEntry] {
        self.clipboard.entries()
    }

    /// 是否记录剪贴板。
    pub fn records_clipboard(&self) -> bool {
        self.clipboard.records()
    }

    /// 打开/关闭记录剪贴板（任务单 08 的设置窗口调用）。
    pub fn set_records_clipboard(&mut self, on: bool) {
        self.clipboard.set_records(on);
    }

    /// 剪贴板保留天数。
    pub fn clipboard_retention_days(&self) -> u32 {
        self.clipboard.retention_days()
    }

    /// 设置保留天数（夹到 1–30）；调用方随后应调 [`Assistant::prune_clipboard_history`]。
    pub fn set_clipboard_retention_days(&mut self, days: u32) {
        self.clipboard.set_retention_days(days);
    }
}

/// Unix 整秒转时间点（可为负）。
fn unix_time(secs: i64) -> SystemTime {
    use std::time::{Duration, UNIX_EPOCH};
    if secs >= 0 {
        UNIX_EPOCH + Duration::from_secs(secs as u64)
    } else {
        UNIX_EPOCH - Duration::from_secs(secs.unsigned_abs())
    }
}
