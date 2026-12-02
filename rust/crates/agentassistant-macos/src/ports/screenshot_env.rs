//! 截图环境接口的 macOS 实现（任务单 09）：CFPreferences、getxattr、lstat 身份、目录列表、剪贴板。
//!
//! 两种模式：
//! - 系统模式：读 `com.apple.screencapture` 偏好得到截图目标与目录，剪贴板用通用剪贴板；
//! - 隔离目录模式（e2e，对应原版 `watchDirectory`）：只监视给定目录，目标恒为文件，不碰剪贴板与系统偏好。

use std::ffi::CString;
use std::fs;
use std::os::macos::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use agentassistant_core::ports::{ClipboardSnapshot, ScreenshotEnvironment, ScreenshotFileInfo};
use objc2_app_kit::{
    NSBitmapImageFileType, NSBitmapImageRep, NSPasteboard, NSPasteboardTypePNG,
    NSPasteboardTypeTIFF,
};
use objc2_core_foundation::{CFPreferencesAppSynchronize, CFPreferencesCopyAppValue, CFString};
use objc2_foundation::{NSDictionary, NSString};

const PREF_DOMAIN: &str = "com.apple.screencapture";
const XATTR_SCREEN_CAPTURE: &str = "com.apple.metadata:kMDItemIsScreenCapture";

/// 系统截图环境。
pub struct SystemScreenshotEnv {
    /// `Some` 为隔离目录模式。
    isolated: Option<PathBuf>,
}

impl SystemScreenshotEnv {
    /// 系统模式。
    pub fn system() -> Self {
        Self { isolated: None }
    }

    /// 隔离目录模式：只监视 `dir`。
    pub fn isolated(dir: PathBuf) -> Self {
        Self {
            isolated: Some(dir),
        }
    }

    /// 读 `com.apple.screencapture` 的字符串偏好，依次尝试给定键。
    fn pref_string(keys: &[&str]) -> Option<String> {
        let domain = CFString::from_str(PREF_DOMAIN);
        CFPreferencesAppSynchronize(&domain);
        for key in keys {
            let key = CFString::from_str(key);
            if let Some(value) = CFPreferencesCopyAppValue(&key, &domain) {
                if let Ok(s) = value.downcast::<CFString>() {
                    return Some(s.to_string());
                }
            }
        }
        None
    }
}

/// 展开开头的 `~`。
fn expand_tilde(path: &str) -> PathBuf {
    match path.strip_prefix('~') {
        Some(rest) => {
            let home = std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_default();
            home.join(rest.trim_start_matches('/'))
        }
        None => PathBuf::from(path),
    }
}

/// 是否带系统截图标记（getxattr 存在即算）。
fn has_screen_capture_xattr(path: &Path) -> bool {
    let (Ok(p), Ok(k)) = (
        CString::new(path.as_os_str().as_encoded_bytes()),
        CString::new(XATTR_SCREEN_CAPTURE),
    ) else {
        return false;
    };
    // SAFETY: 两个参数都是有效的 NUL 结尾字符串；size 为 0 时只查询长度，不写缓冲区。
    unsafe { libc::getxattr(p.as_ptr(), k.as_ptr(), std::ptr::null_mut(), 0, 0, 0) > 0 }
}

impl ScreenshotEnvironment for SystemScreenshotEnv {
    fn clipboard_target(&self) -> bool {
        if self.isolated.is_some() {
            return false;
        }
        Self::pref_string(&["target-screenshot", "target"]).is_some_and(|t| t == "clipboard")
    }

    fn watch_directories(&self) -> Vec<PathBuf> {
        if let Some(dir) = &self.isolated {
            return vec![dir.clone()];
        }
        // 优先截图专用设置，不扫描以前的输出目录。
        if let Some(path) = Self::pref_string(&["location-screenshot", "location"])
            .filter(|p| p.starts_with('/') || p.starts_with('~'))
        {
            return vec![expand_tilde(&path)];
        }
        vec![expand_tilde("~/Desktop")]
    }

    fn list_directory(&self, dir: &Path) -> Result<Vec<PathBuf>, String> {
        let entries = fs::read_dir(dir).map_err(|e| e.to_string())?;
        Ok(entries.flatten().map(|e| e.path()).collect())
    }

    fn file_info(&self, path: &Path) -> Option<ScreenshotFileInfo> {
        let meta = fs::symlink_metadata(path).ok()?;
        let identity = format!(
            "file:{}:{}:{}:{}",
            meta.st_dev(),
            meta.st_ino(),
            meta.st_birthtime(),
            meta.st_birthtime_nsec()
        );
        let created = meta.created().ok().or_else(|| {
            u64::try_from(meta.st_birthtime())
                .ok()
                .map(|s| UNIX_EPOCH + Duration::from_secs(s))
        })?;
        Some(ScreenshotFileInfo {
            identity,
            created,
            modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            size: meta.len(),
            is_regular: meta.is_file(),
            system_marked: has_screen_capture_xattr(path),
        })
    }

    fn read_file(&self, path: &Path) -> Result<Vec<u8>, String> {
        fs::read(path).map_err(|e| e.to_string())
    }

    fn clipboard_change_count(&self) -> i64 {
        if self.isolated.is_some() {
            return 0;
        }
        NSPasteboard::generalPasteboard().changeCount() as i64
    }

    fn clipboard_snapshot(&self, known_count: i64) -> Option<ClipboardSnapshot> {
        if self.isolated.is_some() {
            return None;
        }
        let board = NSPasteboard::generalPasteboard();
        let count = board.changeCount() as i64;
        if count == known_count {
            return None;
        }
        let types = board
            .types()
            .map(|t| t.iter().map(|s| s.to_string()).collect())
            .unwrap_or_default();
        // 优先 PNG；否则 TIFF / HEIC / HEIF 转 PNG。
        let png = board
            .dataForType(unsafe { NSPasteboardTypePNG })
            .map(|d| d.to_vec())
            .or_else(|| {
                let candidates = [
                    unsafe { NSPasteboardTypeTIFF }.to_owned(),
                    NSString::from_str("public.heic"),
                    NSString::from_str("public.heif"),
                ];
                candidates.iter().find_map(|ty| {
                    let data = board.dataForType(ty)?;
                    let rep = NSBitmapImageRep::imageRepWithData(&data)?;
                    let png = unsafe {
                        rep.representationUsingType_properties(
                            NSBitmapImageFileType::PNG,
                            &NSDictionary::new(),
                        )
                    }?;
                    Some(png.to_vec())
                })
            });
        Some(ClipboardSnapshot {
            change_count: count,
            types,
            png,
        })
    }
}
