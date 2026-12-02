//! 截图环境接口：截图目标与目录偏好、目录列表、文件身份、截图标记、读文件字节、剪贴板快照
//! （规格“截图接收”条目；原版 `ScreenshotMonitor.swift` 里所有触碰系统的部分）。

use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// 一个文件的截图相关元数据（由外壳经 lstat / getxattr / 文件属性取得）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenshotFileInfo {
    /// 身份键，格式 `file:<设备号>:<inode>:<创建秒>:<创建纳秒>`。
    pub identity: String,
    /// 创建时间。
    pub created: SystemTime,
    /// 修改时间。
    pub modified: SystemTime,
    /// 字节数。
    pub size: u64,
    /// 是否常规文件。
    pub is_regular: bool,
    /// 是否带系统截图标记（xattr `com.apple.metadata:kMDItemIsScreenCapture`）。
    pub system_marked: bool,
}

/// 剪贴板快照：变化计数、类型列表与已转成 PNG 的图片字节（HEIC/TIFF 由外壳先转 PNG）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClipboardSnapshot {
    pub change_count: i64,
    pub types: Vec<String>,
    pub png: Option<Vec<u8>>,
}

/// 截图环境（只在主线程使用）。
pub trait ScreenshotEnvironment {
    /// 系统是否把截图输出到剪贴板（`target-screenshot` 否则 `target` 为 `clipboard`）。
    /// 隔离目录模式恒为 false。
    fn clipboard_target(&self) -> bool;
    /// 要监视的截图目录。每次调用不应访问目录内容。
    fn watch_directories(&self) -> Vec<PathBuf>;
    /// 列出目录下的条目路径（含隐藏文件，由核心过滤）；目录不可读返回错误文案。
    fn list_directory(&self, dir: &Path) -> Result<Vec<PathBuf>, String>;
    /// 取文件元数据；取不到返回 `None`。
    fn file_info(&self, path: &Path) -> Option<ScreenshotFileInfo>;
    /// 读文件全部字节；失败返回错误文案。
    fn read_file(&self, path: &Path) -> Result<Vec<u8>, String>;
    /// 当前剪贴板变化计数。不支持剪贴板的环境返回 0。
    fn clipboard_change_count(&self) -> i64;
    /// 剪贴板相对 `known_count` 有变化时返回快照，否则 `None`。隔离目录模式恒为 `None`。
    fn clipboard_snapshot(&self, known_count: i64) -> Option<ClipboardSnapshot>;
}
