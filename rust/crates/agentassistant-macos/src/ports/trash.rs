//! 回收站接口的 macOS 实现：`NSFileManager trashItemAtURL`（文件进访达废纸篓，可从废纸篓放回）。

use std::io;
use std::path::Path;

use agentassistant_core::ports::Trash;
use objc2_foundation::{NSFileManager, NSString, NSURL};

/// 访达废纸篓。
pub struct FinderTrash;

impl Trash for FinderTrash {
    /// 输入：文件绝对路径。输出：成功后文件位于废纸篓；失败返回带系统说明的 I/O 错误。
    /// `NSFileManager::defaultManager` 与 `trashItemAtURL` 线程安全，可在任意线程调用。
    fn move_to_trash(&self, path: &Path) -> io::Result<()> {
        let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
        NSFileManager::defaultManager()
            .trashItemAtURL_resultingItemURL_error(&url, None)
            .map_err(|e| io::Error::other(e.localizedDescription().to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 手动验证（会短暂写入真实废纸篓并自行清理）：`cargo test -p agentassistant-macos -- --ignored`。
    #[test]
    #[ignore = "会触碰真实废纸篓，仅手动运行"]
    fn 移到废纸篓后原处消失() {
        let name = format!("aars-trash-test-{}.txt", std::process::id());
        let path = std::env::temp_dir().join(&name);
        std::fs::write(&path, "x").unwrap();
        FinderTrash.move_to_trash(&path).unwrap();
        assert!(!path.exists());
        let trashed = std::path::PathBuf::from(std::env::var("HOME").unwrap())
            .join(".Trash")
            .join(&name);
        assert!(trashed.exists(), "应出现在废纸篓");
        let _ = std::fs::remove_file(trashed);
    }
}
