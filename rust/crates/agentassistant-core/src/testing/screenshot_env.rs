//! 内存截图环境：文件元数据（创建时间、截图标记）由测试控制，字节同时写到真实磁盘
//! （门面导入走真实复制）。不访问任何系统偏好。

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::ports::{ClipboardSnapshot, ScreenshotEnvironment, ScreenshotFileInfo};

/// 内存截图环境。
#[derive(Default)]
pub struct MemoryScreenshotEnv {
    dirs: RefCell<Vec<PathBuf>>,
    files: RefCell<BTreeMap<PathBuf, ScreenshotFileInfo>>,
    errors: RefCell<BTreeMap<PathBuf, String>>,
    clipboard_target: Cell<bool>,
    clipboard: RefCell<ClipboardSnapshot>,
    list_calls: Cell<usize>,
    next_inode: Cell<u64>,
}

impl MemoryScreenshotEnv {
    /// 设置监视目录。
    pub fn set_directories(&self, dirs: Vec<PathBuf>) {
        *self.dirs.borrow_mut() = dirs;
    }

    /// 设置系统截图是否输出到剪贴板。
    pub fn set_clipboard_target(&self, on: bool) {
        self.clipboard_target.set(on);
    }

    /// 让某目录不可读（列目录返回该文案）。
    pub fn set_directory_error(&self, dir: &Path, message: &str) {
        self.errors
            .borrow_mut()
            .insert(dir.to_path_buf(), message.to_string());
    }

    /// 写入一个文件：真实写盘，并以给定创建时间与截图标记登记元数据。每次写入得到新 inode。
    pub fn write_file(&self, path: &Path, bytes: &[u8], created: SystemTime, system_marked: bool) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
        let inode = self.next_inode.get() + 1;
        self.next_inode.set(inode);
        let since = created
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or(Duration::ZERO);
        self.files.borrow_mut().insert(
            path.to_path_buf(),
            ScreenshotFileInfo {
                identity: format!(
                    "file:1:{inode}:{}:{}",
                    since.as_secs(),
                    since.subsec_nanos()
                ),
                created,
                modified: created,
                size: bytes.len() as u64,
                is_regular: true,
                system_marked,
            },
        );
    }

    /// 删除文件（磁盘与元数据）。
    pub fn remove_file(&self, path: &Path) {
        self.files.borrow_mut().remove(path);
        let _ = fs::remove_file(path);
    }

    /// 设置当前剪贴板内容。
    pub fn set_clipboard(&self, snapshot: ClipboardSnapshot) {
        *self.clipboard.borrow_mut() = snapshot;
    }

    /// 列目录被调用的次数（验证“空闲时不访问截图目录”）。
    pub fn list_calls(&self) -> usize {
        self.list_calls.get()
    }
}

impl ScreenshotEnvironment for MemoryScreenshotEnv {
    fn clipboard_target(&self) -> bool {
        self.clipboard_target.get()
    }
    fn watch_directories(&self) -> Vec<PathBuf> {
        self.dirs.borrow().clone()
    }
    fn list_directory(&self, dir: &Path) -> Result<Vec<PathBuf>, String> {
        self.list_calls.set(self.list_calls.get() + 1);
        if let Some(message) = self.errors.borrow().get(dir) {
            return Err(message.clone());
        }
        Ok(self
            .files
            .borrow()
            .keys()
            .filter(|p| p.parent() == Some(dir))
            .cloned()
            .collect())
    }
    fn file_info(&self, path: &Path) -> Option<ScreenshotFileInfo> {
        self.files.borrow().get(path).cloned()
    }
    fn read_file(&self, path: &Path) -> Result<Vec<u8>, String> {
        fs::read(path).map_err(|e| e.to_string())
    }
    fn clipboard_change_count(&self) -> i64 {
        self.clipboard.borrow().change_count
    }
    fn clipboard_snapshot(&self, known_count: i64) -> Option<ClipboardSnapshot> {
        let snap = self.clipboard.borrow();
        (snap.change_count != known_count).then(|| snap.clone())
    }
}
