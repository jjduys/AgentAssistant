//! 门面·设置读取与应用（任务单 08）。
//!
//! 读取：[`Assistant::settings`]；应用：[`Assistant::apply_settings`] 校验（冲突、试注册）、写盘并让
//! 触发角、保留天数（立即清理）、记录开关生效。快捷键的实际注册、轮询启停由外壳按新值执行。

use super::Assistant;
use crate::error::{CoreError, CoreResult};
use crate::settings::AppSettings;

/// 快捷键重复时的提示。
pub const SHORTCUT_CONFLICT_MESSAGE: &str = "不同功能不能使用相同的快捷键。";
/// 快捷键试注册失败时的提示。
pub const SHORTCUT_TAKEN_MESSAGE: &str = "快捷键被系统或其他应用占用，请更换组合键。";
/// 快捷键不合法时的提示（设置窗口录入器只产生合法值，这里是核心自己的兜底）。
pub const SHORTCUT_INVALID_MESSAGE: &str = "快捷键无效，至少需要包含 Control、Option 或 Command。";

impl Assistant {
    /// 当前生效的设置。
    pub fn settings(&self) -> &AppSettings {
        self.settings.value()
    }

    /// 应用并保存一份新设置。
    ///
    /// 输入：新设置（保留天数会夹到 1–30）。
    /// 输出：成功时返回“剪贴板历史文件是否因立即清理而被改写”（外壳据此刷新编辑窗口与吊栏）；
    /// 快捷键无效、重复、试注册失败或写盘失败时返回错误，当前设置与已生效的行为都不变。
    /// 成功后：触发角、保留天数（立即清理一次）、记录开关已按新值生效。
    pub fn apply_settings(&mut self, mut value: AppSettings) -> CoreResult<bool> {
        value.clipboard_retention_days = value.clipboard_retention_days.clamp(1, 30);
        let shortcuts = [
            &value.shelf_shortcut,
            &value.latest_shortcut,
            &value.clipboard_shortcut,
        ];
        if shortcuts.iter().any(|s| !s.is_valid()) {
            return Err(CoreError::user(SHORTCUT_INVALID_MESSAGE));
        }
        if value.any_shortcut_conflict() {
            return Err(CoreError::user(SHORTCUT_CONFLICT_MESSAGE));
        }
        if !shortcuts.iter().all(|s| self.ports.hotkeys.can_register(s)) {
            return Err(CoreError::user(SHORTCUT_TAKEN_MESSAGE));
        }
        self.settings.save(value)?;
        self.sync_loaded_settings();
        // 清理失败不让保存失败：设置已落盘，下次定期清理会再试。
        Ok(self.prune_clipboard_history().unwrap_or(false))
    }

    /// 把当前设置下发到各功能（打开时与保存后调用）：触发角、记录开关、保留天数。
    pub(crate) fn sync_loaded_settings(&mut self) {
        let value = self.settings.value().clone();
        self.shelf.trigger_corner = value.trigger_corner;
        self.clipboard.set_records(value.records_clipboard);
        self.clipboard
            .set_retention_days(value.clipboard_retention_days);
    }
}
