//! 内存回收站：记录被移出的路径并从磁盘删除该文件（测试只观察“文件离开存储目录”）。

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::ports::Trash;

/// 内存回收站。
#[derive(Debug, Default)]
pub struct MemoryTrash {
    moved: Mutex<Vec<PathBuf>>,
}

impl MemoryTrash {
    /// 已移出的路径，按调用顺序。
    pub fn moved(&self) -> Vec<PathBuf> {
        self.moved.lock().unwrap().clone()
    }
}

impl Trash for MemoryTrash {
    fn move_to_trash(&self, path: &Path) -> io::Result<()> {
        std::fs::remove_file(path)?;
        self.moved.lock().unwrap().push(path.to_path_buf());
        Ok(())
    }
}
