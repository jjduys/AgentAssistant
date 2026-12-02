//! 门面·永不睡眠（任务单 06）：状态读取、分步操作（开始 → 后台执行 → 完成）与同步便捷方法。

use super::Assistant;
use crate::sleep::{SleepJob, SleepOutcome, SleepState};

impl Assistant {
    /// 当前永不睡眠状态。
    pub fn sleep_state(&self) -> &SleepState {
        self.sleep.state()
    }

    /// 菜单状态行标题。
    pub fn sleep_status_title(&self) -> &'static str {
        self.sleep.state().title()
    }

    /// 菜单状态行提示（不可用时为错误文案）。
    pub fn sleep_status_tooltip(&self) -> String {
        self.sleep.tooltip()
    }

    /// 开关菜单项标题（“开启永不睡眠”/“关闭永不睡眠”）。
    pub fn sleep_toggle_title(&self) -> &'static str {
        self.sleep.toggle_title()
    }

    /// 是否正在执行操作；为真时开关与“刷新状态”应禁用。
    pub fn sleep_is_working(&self) -> bool {
        self.sleep.is_working()
    }

    /// 开始刷新：返回要送去后台线程执行的任务；工作中返回 `None`。
    pub fn begin_sleep_refresh(&mut self) -> Option<SleepJob> {
        self.sleep.begin_refresh(self.ports.commands.clone())
    }

    /// 开始切换：返回要送去后台线程执行的任务；工作中返回 `None`。
    pub fn begin_sleep_toggle(&mut self) -> Option<SleepJob> {
        self.sleep.begin_toggle(self.ports.commands.clone())
    }

    /// 完成后台任务并更新状态。输出：需要弹给用户的错误文案（取消授权为 `None`）。
    pub fn finish_sleep(&mut self, outcome: SleepOutcome) -> Option<String> {
        self.sleep.finish(outcome)
    }

    /// 同步刷新（测试与简单调用方用）：开始、执行、完成三步合一。
    pub fn refresh_sleep_blocking(&mut self) -> Option<String> {
        let job = self.begin_sleep_refresh()?;
        self.finish_sleep(job.run())
    }

    /// 同步切换（测试与简单调用方用）。输出：需要弹出的错误文案。
    pub fn toggle_sleep_blocking(&mut self) -> Option<String> {
        let job = self.begin_sleep_toggle()?;
        self.finish_sleep(job.run())
    }
}
