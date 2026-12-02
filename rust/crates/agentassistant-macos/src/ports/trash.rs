//! 回收站接口的 macOS 实现（任务单 04 用 NSFileManager `trashItemAtURL` 实现；此前一律报错）。

use std::io;
use std::path::Path;

use agentassistant_core::ports::Trash;

/// 访达废纸篓。
pub struct FinderTrash;

impl Trash for FinderTrash {
    fn move_to_trash(&self, path: &Path) -> io::Result<()> {
        Err(io::Error::other(format!(
            "尚未实现移到废纸篓（任务单 04）：{}",
            path.display()
        )))
    }
}
