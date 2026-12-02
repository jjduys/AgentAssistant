//! 门面·吊栏卡片（任务单 02）：近期文件卡片视图模型、吊栏位置、访问记录。

use std::time::SystemTime;

use super::Assistant;
use crate::error::CoreResult;
use crate::shelf_policy::{Rect, ShelfView, TriggerCorner};
use crate::store::SHELF_RETENTION;

impl Assistant {
    /// 吊栏要显示的内容：最近 3 天访问过的托管文件，每个一张卡片，左旧右新。
    /// 每次调用都重新读取磁盘；外壳比较 [`ShelfView::signature`] 决定是否重建界面。
    pub fn shelf_view(&self) -> CoreResult<ShelfView> {
        let now = self.ports.clock.now();
        let recent = self.store.recent_files(now, SHELF_RETENTION)?;
        Ok(ShelfView::build(&self.store, &recent))
    }

    /// 当前触发角（默认左上角）。
    pub fn trigger_corner(&self) -> TriggerCorner {
        self.shelf.trigger_corner
    }

    /// 改变触发角（任务单 08 设置生效时调用）。
    pub fn set_trigger_corner(&mut self, corner: TriggerCorner) {
        self.shelf.trigger_corner = corner;
    }

    /// 按当前触发角计算吊栏窗口位置。输入：吊栏所在屏幕的可见区。
    pub fn shelf_frame(&self, visible: Rect) -> Rect {
        self.shelf.trigger_corner.shelf_frame(visible)
    }

    /// 记录某托管文件在给定时刻被访问（打开、编辑、拖出被接收），使其成为最新。
    /// 输入：文件名、访问时间。输出：访问记录写入失败时返回错误。
    pub fn record_access_at(&mut self, name: &str, at: SystemTime) -> CoreResult<()> {
        self.store.record_access(name, at)
    }
}
