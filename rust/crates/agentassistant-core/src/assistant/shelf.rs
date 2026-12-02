//! 门面·吊栏卡片（任务单 01 示踪弹；任务单 02 扩展为近期文件卡片视图模型与折叠）。

use super::Assistant;
use crate::error::CoreResult;

impl Assistant {
    /// 吊栏要展示的托管文件名（每个一张卡片）。
    /// 输出：存储目录中可见常规文件的文件名，按文件名升序；每次调用都重新读取磁盘。
    pub fn file_names(&self) -> CoreResult<Vec<String>> {
        self.store.file_names()
    }
}
