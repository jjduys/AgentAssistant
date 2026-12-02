//! 回收站接口：移出托管文件时把它移到系统废纸篓（签名归属任务单 04）。

use std::io;
use std::path::Path;

/// 系统回收站。
pub trait Trash: Send + Sync {
    /// 输入：要移出的文件绝对路径。输出：成功或底层错误；成功后文件不再位于原处。
    fn move_to_trash(&self, path: &Path) -> io::Result<()>;
}
