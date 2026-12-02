//! 托管文件存储（Store）：存储目录的打开、列举、访问记录与读写（规格“托管文件存储”）。
//!
//! - 存储目录平铺保存全部托管文件；隐藏文件（含 `.access-history.json`）不算托管文件；
//! - 访问记录键为文件名、值为 Apple 参考日期（2001-01-01 UTC）起的秒数（`f64`），
//!   与 Swift 版 `JSONEncoder` 默认日期策略写出的 `.access-history.json` 互通；
//! - 所有“当前时间”由调用方传入（门面从时钟接口取），本模块不读系统时钟，便于测试；
//! - 移出（回收站）归任务单 04，粘贴图片、导入入口的门面方法归任务单 03。

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::assistant::OpenContext;
use crate::error::{CoreError, CoreResult};

/// 受支持的扩展名（小写比较），行为清单 `Models.swift:4`。
pub const SUPPORTED_EXTENSIONS: &[&str] = &[
    "md", "markdown", "json", "xml", "txt", "csv", "png", "jpg", "jpeg", "gif", "heic", "heif",
    "tif", "tiff", "webp", "bmp",
];
/// 图片扩展名，行为清单 `Models.swift:5`。
pub const IMAGE_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "heic", "heif", "tif", "tiff", "webp", "bmp",
];
/// 剪贴板历史托管文件的固定文件名（任务单 07 生成内容）。
pub const CLIPBOARD_HISTORY_FILE_NAME: &str = "剪贴板历史.md";
/// 吊栏保留期：只显示最近 3 天访问过的文件。
pub const SHELF_RETENTION: Duration = Duration::from_secs(3 * 24 * 60 * 60);

/// Apple 参考日期（2001-01-01 UTC）相对 Unix 纪元的秒数。
const APPLE_EPOCH_OFFSET_SECS: f64 = 978_307_200.0;
/// 访问记录文件名（隐藏文件，位于存储目录内）。
const HISTORY_FILE_NAME: &str = ".access-history.json";

/// 时间转 Apple 参考日期秒数。输入：时间点。输出：秒数（早于 2001 年为负）。
pub fn apple_seconds(time: SystemTime) -> f64 {
    let unix = match time.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_secs_f64(),
        Err(e) => -e.duration().as_secs_f64(),
    };
    unix - APPLE_EPOCH_OFFSET_SECS
}

/// Apple 参考日期秒数转时间。输入：秒数（可为负）。输出：时间点；超出可表示范围时退化为 Unix 纪元。
pub fn system_time_from_apple(seconds: f64) -> SystemTime {
    let unix = seconds + APPLE_EPOCH_OFFSET_SECS;
    let magnitude = Duration::try_from_secs_f64(unix.abs()).unwrap_or(Duration::ZERO);
    if unix >= 0.0 {
        UNIX_EPOCH.checked_add(magnitude).unwrap_or(UNIX_EPOCH)
    } else {
        UNIX_EPOCH.checked_sub(magnitude).unwrap_or(UNIX_EPOCH)
    }
}

/// 取文件名的小写扩展名（无扩展名返回空串）。
fn extension_of(name: &str) -> String {
    match name.rfind('.') {
        Some(i) if i > 0 => name[i + 1..].to_lowercase(),
        _ => String::new(),
    }
}

/// 扩展名是否受支持。输入：文件名。
pub fn is_supported_name(name: &str) -> bool {
    SUPPORTED_EXTENSIONS.contains(&extension_of(name).as_str())
}

/// 一个托管文件的元信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MountedFile {
    /// 文件名（存储目录内的唯一键）。
    pub name: String,
    /// 访问时间：访问记录，缺失时回退为 `max(创建时间, 修改时间)`。
    pub last_accessed: SystemTime,
    /// 文件修改时间（用于吊栏刷新签名）。
    pub modified: SystemTime,
}

impl MountedFile {
    /// 小写扩展名。
    pub fn ext(&self) -> String {
        extension_of(&self.name)
    }

    /// 是否图片文件。
    pub fn is_image(&self) -> bool {
        IMAGE_EXTENSIONS.contains(&self.ext().as_str())
    }

    /// 是否剪贴板历史文件。
    pub fn is_clipboard_history(&self) -> bool {
        self.name == CLIPBOARD_HISTORY_FILE_NAME
    }
}

/// 存储目录句柄。
#[derive(Debug)]
pub struct Store {
    dir: PathBuf,
    /// 访问记录：文件名 → Apple 参考日期秒数。
    history: BTreeMap<String, f64>,
}

impl Store {
    /// 门面打开流程：以数据根的存储目录打开。
    pub(crate) fn open(ctx: &OpenContext<'_>) -> CoreResult<Self> {
        Self::open_at(&ctx.root.files_dir())
    }

    /// 打开存储目录，不存在则连同中间目录一起创建。
    /// 输入：存储目录路径。输出：存储句柄；无法创建时返回带“存储目录”字样的错误，
    /// 访问记录存在但无法解析时同样失败（外壳应弹窗并退出，行为清单 `App.swift:34`）。
    pub fn open_at(dir: &Path) -> CoreResult<Self> {
        fs::create_dir_all(dir)
            .map_err(|e| CoreError::io(format!("无法创建存储目录 {}", dir.display()), e))?;
        let history_path = dir.join(HISTORY_FILE_NAME);
        let history = if history_path.exists() {
            let bytes = fs::read(&history_path).map_err(|e| {
                CoreError::io(format!("无法读取访问记录 {}", history_path.display()), e)
            })?;
            serde_json::from_slice::<BTreeMap<String, f64>>(&bytes).map_err(|e| {
                CoreError::user(format!(
                    "访问记录已损坏，无法打开存储目录 {}：{e}",
                    dir.display()
                ))
            })?
        } else {
            BTreeMap::new()
        };
        Ok(Self {
            dir: dir.to_path_buf(),
            history,
        })
    }

    /// 存储目录路径。
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// 某托管文件的完整路径。输入：文件名。
    pub fn path_of(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// 列出托管文件：跳过隐藏文件，只认受支持扩展名的常规文件；
    /// 按访问时间旧→新排序，相同时按文件名升序。每次调用都重新读取磁盘。
    pub fn files(&self) -> CoreResult<Vec<MountedFile>> {
        let entries = fs::read_dir(&self.dir)
            .map_err(|e| CoreError::io(format!("无法读取存储目录 {}", self.dir.display()), e))?;
        let mut files = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|e| CoreError::io("无法读取存储目录条目", e))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || !is_supported_name(&name) {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if !meta.is_file() {
                continue;
            }
            let modified = meta.modified().unwrap_or(UNIX_EPOCH);
            let fallback = meta.created().map_or(modified, |c| c.max(modified));
            let last_accessed = self
                .history
                .get(&name)
                .map_or(fallback, |s| system_time_from_apple(*s));
            files.push(MountedFile {
                name,
                last_accessed,
                modified,
            });
        }
        files.sort_by(|a, b| {
            a.last_accessed
                .cmp(&b.last_accessed)
                .then_with(|| a.name.cmp(&b.name))
        });
        Ok(files)
    }

    /// 近期文件：访问时间落在 `now - within` 及以后（含边界），旧→新。更早的文件只隐藏不删除。
    pub fn recent_files(&self, now: SystemTime, within: Duration) -> CoreResult<Vec<MountedFile>> {
        let cutoff = now.checked_sub(within).unwrap_or(UNIX_EPOCH);
        Ok(self
            .files()?
            .into_iter()
            .filter(|f| f.last_accessed >= cutoff)
            .collect())
    }

    /// 最近访问的文件（不受 3 天窗口限制）；存储目录里没有托管文件时为 `None`。
    pub fn latest_file(&self) -> CoreResult<Option<MountedFile>> {
        Ok(self.files()?.pop())
    }

    /// 记录访问：以文件名为键，整份记录原子重写；写入成功后才更新内存。
    pub fn record_access(&mut self, name: &str, at: SystemTime) -> CoreResult<()> {
        let mut next = self.history.clone();
        next.insert(name.to_string(), apple_seconds(at));
        let bytes = serde_json::to_vec(&next)
            .map_err(|e| CoreError::user(format!("无法编码访问记录：{e}")))?;
        atomic_write(&self.dir.join(HISTORY_FILE_NAME), &bytes)?;
        self.history = next;
        Ok(())
    }

    /// 重名避让：目录中已有同名文件时在扩展名前追加 ` 2`、` 3`…（如 `a 2.txt`）。
    /// 输入：期望文件名（带目录部分时只取最后一段）。输出：存储目录中尚未占用的文件名。
    pub fn unique_name(&self, name: &str) -> String {
        let clean = Path::new(name)
            .file_name()
            .map_or_else(|| name.to_string(), |n| n.to_string_lossy().into_owned());
        if !self.dir.join(&clean).exists() {
            return clean;
        }
        let (base, ext) = match clean.rfind('.') {
            Some(i) if i > 0 => (&clean[..i], &clean[i + 1..]),
            _ => (clean.as_str(), ""),
        };
        let mut n = 2;
        loop {
            let candidate = if ext.is_empty() {
                format!("{base} {n}")
            } else {
                format!("{base} {n}.{ext}")
            };
            if !self.dir.join(&candidate).exists() {
                return candidate;
            }
            n += 1;
        }
    }

    /// 导入：把外部文件复制进存储目录（原文件保留），副本修改时间设为 `at` 并记录访问。
    /// 输出：副本文件名；扩展名不受支持或不是常规文件时返回“不支持这个文件：<名>”。
    pub fn import_file(&mut self, source: &Path, at: SystemTime) -> CoreResult<String> {
        let source_name = source
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let is_regular = fs::metadata(source).map(|m| m.is_file()).unwrap_or(false);
        if !is_supported_name(&source_name) || !is_regular {
            return Err(CoreError::user(format!("不支持这个文件：{source_name}")));
        }
        let name = self.unique_name(&source_name);
        let target = self.dir.join(&name);
        fs::copy(source, &target)
            .map_err(|e| CoreError::io(format!("无法导入文件 {source_name}"), e))?;
        // 只读方式打开即可设置修改时间（futimens 对文件属主不要求写权限）；
        // 之后任一步失败都删除副本，避免留下无访问记录的文件。
        let finish = (|| -> CoreResult<()> {
            fs::File::open(&target)
                .and_then(|f| f.set_modified(at))
                .map_err(|e| CoreError::io(format!("无法更新文件修改时间 {name}"), e))?;
            self.record_access(&name, at)
        })();
        if let Err(e) = finish {
            let _ = fs::remove_file(&target);
            return Err(e);
        }
        Ok(name)
    }

    /// 新建：以重名避让后的文件名原子写入内容并记录访问。输出：实际文件名。
    pub fn create(&mut self, name: &str, data: &[u8], at: SystemTime) -> CoreResult<String> {
        let name = self.unique_name(name);
        let path = self.dir.join(&name);
        atomic_write(&path, data)?;
        if let Err(e) = self.record_access(&name, at) {
            // 重名避让保证这是新文件，失败时删掉以免留下无访问记录的孤儿
            let _ = fs::remove_file(&path);
            return Err(e);
        }
        Ok(name)
    }

    /// 保存文本：UTF-8（无 BOM）原子写入并记录访问。输入：文件名、文本、时间。
    pub fn save_text(&mut self, name: &str, text: &str, at: SystemTime) -> CoreResult<()> {
        atomic_write(&self.dir.join(name), text.as_bytes())?;
        self.record_access(name, at)
    }

    /// 粘贴文字：新建 `便签-<戳>.md`。输入：文本、时间戳串（`yyyyMMdd-HHmmss`）。输出：文件名。
    pub fn create_pasted_text(
        &mut self,
        text: &str,
        stamp: &str,
        at: SystemTime,
    ) -> CoreResult<String> {
        self.create(&format!("便签-{stamp}.md"), text.as_bytes(), at)
    }

    /// 读取文本：UTF-8（去掉开头 BOM），或带 BOM 的 UTF-16；不改变访问记录。
    /// 输入：文件名。输出：文本；编码不符时返回“文件不是 UTF-8 或带 BOM 的 UTF-16 文本。请转换编码后导入。”
    pub fn read_text(&self, name: &str) -> CoreResult<String> {
        let path = self.dir.join(name);
        let bytes =
            fs::read(&path).map_err(|e| CoreError::io(format!("无法读取文件 {name}"), e))?;
        decode_text(&bytes)
    }

    /// 读取文件开头至多 `limit` 字节（卡片摘录用）。读取失败返回空。
    pub fn read_head(&self, name: &str, limit: usize) -> Vec<u8> {
        let Ok(file) = fs::File::open(self.dir.join(name)) else {
            return Vec::new();
        };
        let mut buf = Vec::new();
        let _ = file.take(limit as u64).read_to_end(&mut buf);
        buf
    }
}

/// 文本解码规则（行为清单 `Models.swift:184-189`）。
/// UTF-16 的 BOM 同样被去掉（推断：Foundation 的 `.utf16` 解码会消费 BOM）。
pub fn decode_text(bytes: &[u8]) -> CoreResult<String> {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Ok(text.strip_prefix('\u{FEFF}').unwrap_or(text).to_string());
    }
    let big_endian = bytes.starts_with(&[0xFE, 0xFF]);
    if (big_endian || bytes.starts_with(&[0xFF, 0xFE])) && bytes.len() % 2 == 0 {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|p| {
                if big_endian {
                    u16::from_be_bytes([p[0], p[1]])
                } else {
                    u16::from_le_bytes([p[0], p[1]])
                }
            })
            .collect();
        if let Ok(text) = String::from_utf16(&units) {
            return Ok(text);
        }
    }
    Err(CoreError::user(
        "文件不是 UTF-8 或带 BOM 的 UTF-16 文本。请转换编码后导入。",
    ))
}

/// 原子写：先写同目录隐藏临时文件再改名，失败时清理临时文件。
pub(crate) fn atomic_write(path: &Path, bytes: &[u8]) -> CoreResult<()> {
    let file_name = path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let tmp = path.with_file_name(format!(".{file_name}.tmp-{}", std::process::id()));
    let result = fs::write(&tmp, bytes).and_then(|()| fs::rename(&tmp, path));
    if let Err(e) = result {
        let _ = fs::remove_file(&tmp);
        return Err(CoreError::io(format!("无法写入文件 {}", path.display()), e));
    }
    Ok(())
}
