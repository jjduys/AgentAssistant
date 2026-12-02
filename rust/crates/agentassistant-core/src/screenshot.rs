//! 截图接收：截图会话状态机与截图账本（任务单 09，行为清单 §9）。
//!
//! 只在“截图会话”内接收新截图（文件或剪贴板），持久化去重，绝不把截图目录当导入队列。
//! 本模块不读系统时钟、不碰系统：时间由调用方传入，系统能力经 [`ScreenshotEnvironment`] 与
//! [`ImageProbe`]，导入动作由调用方以闭包提供（门面把它接到存储）。

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::assistant::OpenContext;
use crate::error::CoreResult;
use crate::ports::{ClipboardSnapshot, ImageProbe, ScreenshotEnvironment};
use crate::store::{apple_seconds, system_time_from_apple, IMAGE_EXTENSIONS};

/// 默认会话时长。
pub const SESSION_DURATION: Duration = Duration::from_secs(120);
/// 工具栏消失后最多再等的时长。
pub const TOOLBAR_GRACE: Duration = Duration::from_secs(30);
/// 文件写盘稳定时长。
pub const STABLE_FOR: Duration = Duration::from_millis(800);
/// 系统截图工具的应用标识（外壳用来识别启动/激活通知与工具栏窗口）。
pub const CAPTURE_APPLICATIONS: &[&str] =
    &["com.apple.screencaptureui", "com.apple.screenshot.launcher"];
/// 截图文件名前缀（小写比较）。
const SCREENSHOT_PREFIXES: &[&str] = &["screenshot", "screen shot", "截屏", "截图", "屏幕快照"];

/// 空闲状态文案。
pub const STATUS_IDLE: &str = "等待截图操作；历史图片不会自动导入";
const STATUS_WAIT_CLIPBOARD: &str = "等待本次截图写入剪贴板";
const STATUS_WAIT_FILE: &str = "等待本次截图保存为文件";
const STATUS_DONE: &str = "已挂载本次截图";
const STATUS_IMPORT_FAILED: &str = "本次截图导入失败，可用 ⌘V 重试";
const STATUS_LEDGER_UNREADABLE: &str = "截图记录无法读取，已暂停自动挂载；可用 ⌘V";

/// 开始会话的请求。
#[derive(Debug, Clone, Copy)]
pub struct SessionRequest {
    /// 会话时长。
    pub duration: Duration,
    /// 调用方已知的“要写入剪贴板”（如按住 ⌃）；`None` 时按系统配置判断。
    pub clipboard_requested: Option<bool>,
    /// 已有会话时是否重新开始。
    pub restart: bool,
}

impl Default for SessionRequest {
    fn default() -> Self {
        Self {
            duration: SESSION_DURATION,
            clipboard_requested: None,
            restart: false,
        }
    }
}

/// 一次需要执行的导入。
pub enum ImportRequest<'a> {
    /// 把截图目录里的文件复制进存储。
    File(&'a Path),
    /// 把剪贴板里的 PNG 存成文件。
    ClipboardPng(&'a [u8]),
}

#[derive(Debug, Clone, PartialEq)]
struct Receipt {
    identifiers: Vec<String>,
    source: String,
    /// Apple 参考日期秒数。
    processed_at: f64,
}

struct Pending {
    size: u64,
    modified: SystemTime,
    since: SystemTime,
}

/// 截图接收：截图会话状态机与截图账本的运行状态。
pub struct ScreenshotReceiver {
    ledger: PathBuf,
    excluded: PathBuf,
    receipts: Vec<Receipt>,
    processed: HashSet<String>,
    history_ready: bool,
    folders: Vec<PathBuf>,
    baseline: BTreeSet<PathBuf>,
    session_start: Option<SystemTime>,
    deadline: Option<SystemTime>,
    pending: HashMap<String, Pending>,
    clipboard_count: i64,
    clipboard_expected: bool,
    pub(crate) toolbar_visible: bool,
    status: String,
}

impl ScreenshotReceiver {
    /// 打开时加载截图账本。账本存在但无法解析时不报错，而是暂停自动挂载并给出状态文案。
    pub(crate) fn open(ctx: &OpenContext<'_>) -> CoreResult<Self> {
        let mut me = Self {
            ledger: ctx.root.screenshot_ledger(),
            excluded: ctx.root.files_dir(),
            receipts: Vec::new(),
            processed: HashSet::new(),
            history_ready: true,
            folders: Vec::new(),
            baseline: BTreeSet::new(),
            session_start: None,
            deadline: None,
            pending: HashMap::new(),
            clipboard_count: 0,
            clipboard_expected: false,
            toolbar_visible: false,
            status: STATUS_IDLE.to_string(),
        };
        if me.ledger.exists() {
            match fs::read(&me.ledger).ok().and_then(|b| parse_ledger(&b)) {
                Some(receipts) => {
                    me.processed = receipts
                        .iter()
                        .flat_map(|r| r.identifiers.iter().cloned())
                        .collect();
                    me.receipts = receipts;
                }
                None => {
                    me.history_ready = false;
                    me.status = STATUS_LEDGER_UNREADABLE.to_string();
                }
            }
        }
        Ok(me)
    }

    /// 状态文案（供“关于”显示）。
    pub fn status(&self) -> &str {
        &self.status
    }

    /// 是否在截图会话中。
    pub fn session_active(&self) -> bool {
        self.session_start.is_some()
    }

    /// 开始会话。已有会话且非重启、账本不可用时忽略；文件模式先建目录基线，目录不可读则不开始。
    pub fn begin(&mut self, env: &dyn ScreenshotEnvironment, now: SystemTime, req: SessionRequest) {
        if !self.history_ready || (self.session_start.is_some() && !req.restart) {
            return;
        }
        self.cancel();
        self.folders = env.watch_directories();
        self.clipboard_expected = req
            .clipboard_requested
            .unwrap_or_else(|| env.clipboard_target());
        if !self.clipboard_expected && !self.rebase(env) {
            return;
        }
        self.session_start = Some(now);
        self.deadline = Some(now + req.duration);
        self.clipboard_count = env.clipboard_change_count();
        self.status = if self.clipboard_expected {
            STATUS_WAIT_CLIPBOARD
        } else {
            STATUS_WAIT_FILE
        }
        .to_string();
    }

    /// 取消会话。
    pub fn cancel(&mut self) {
        self.session_start = None;
        self.deadline = None;
        self.pending.clear();
        if self.history_ready {
            self.status = STATUS_IDLE.to_string();
        }
    }

    /// 截图工具栏出现/消失。出现时返回 `true`（调用方应开始会话）；消失且会话在身时把截止时间压到至多 30 秒后。
    pub fn toolbar_changed(&mut self, visible: bool, now: SystemTime) -> bool {
        if !self.history_ready {
            return false;
        }
        let was = self.toolbar_visible;
        self.toolbar_visible = visible;
        if !visible && was && self.session_start.is_some() {
            let limit = now + TOOLBAR_GRACE;
            self.deadline = Some(self.deadline.map_or(limit, |d| d.min(limit)));
        }
        visible && !was
    }

    /// 定时扫描（外壳约每 0.4 秒调用一次）：超时结束会话；剪贴板有变化时按剪贴板规则处理；
    /// 文件模式扫描目录。空闲时不访问截图目录。
    pub fn scan(
        &mut self,
        env: &dyn ScreenshotEnvironment,
        images: &dyn ImageProbe,
        now: SystemTime,
        import: &mut dyn FnMut(ImportRequest<'_>) -> bool,
    ) {
        if !self.history_ready {
            return;
        }
        let Some(start) = self.session_start else {
            return;
        };
        if self.deadline.is_some_and(|d| now > d) {
            self.cancel();
            return;
        }
        if let Some(snapshot) = env.clipboard_snapshot(self.clipboard_count) {
            self.receive_clipboard(env, images, now, &snapshot, import);
        }
        if self.session_start.is_none() {
            return;
        }
        // 剪贴板模式的截图不依赖任何输出目录。
        if self.clipboard_expected || env.clipboard_target() {
            return;
        }
        let current = env.watch_directories();
        if current != self.folders {
            self.folders = current;
            self.pending.clear();
            if !self.rebase(env) {
                self.cancel();
                return;
            }
        }
        let files = match self.list_files(env) {
            Ok(files) => files,
            Err(e) => {
                self.status = format!("截图读取失败：{e}");
                return;
            }
        };
        for path in files {
            if self.session_start.is_none() {
                break;
            }
            self.consider_file(env, images, now, start, &path, import);
        }
    }

    fn consider_file(
        &mut self,
        env: &dyn ScreenshotEnvironment,
        images: &dyn ImageProbe,
        now: SystemTime,
        start: SystemTime,
        path: &Path,
        import: &mut dyn FnMut(ImportRequest<'_>) -> bool,
    ) {
        let name = path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let ext = name
            .rsplit_once('.')
            .map_or(String::new(), |(_, e)| e.to_lowercase());
        if self.baseline.contains(path)
            || path.starts_with(&self.excluded)
            || !IMAGE_EXTENSIONS.contains(&ext.as_str())
        {
            return;
        }
        let Some(info) = env.file_info(path) else {
            return;
        };
        let lower = name.to_lowercase();
        let is_shot =
            info.system_marked || SCREENSHOT_PREFIXES.iter().any(|p| lower.starts_with(p));
        if !is_shot
            || !info.is_regular
            || info.created < start
            || info.size == 0
            || self.processed.contains(&info.identity)
        {
            return;
        }
        let stable = self.pending.get(&info.identity).is_some_and(|old| {
            old.size == info.size
                && old.modified == info.modified
                && now.duration_since(old.since).unwrap_or(Duration::ZERO) >= STABLE_FOR
        });
        if stable {
            let Ok(data) = env.read_file(path) else {
                return;
            };
            if !images.can_decode(&data) {
                return;
            }
            let ids = vec![info.identity.clone(), digest(&data)];
            self.deliver(ids, path.to_string_lossy().into_owned(), now, || {
                import(ImportRequest::File(path))
            });
        } else if self
            .pending
            .get(&info.identity)
            .is_none_or(|old| old.size != info.size || old.modified != info.modified)
        {
            self.pending.insert(
                info.identity.clone(),
                Pending {
                    size: info.size,
                    modified: info.modified,
                    since: now,
                },
            );
        }
    }

    /// 收到剪贴板变化。条件：会话在身且未超时、计数有变化、且（带 screencapture 类型、或要求剪贴板、
    /// 或系统配置为剪贴板）、且图片可解码。
    pub fn receive_clipboard(
        &mut self,
        env: &dyn ScreenshotEnvironment,
        images: &dyn ImageProbe,
        now: SystemTime,
        snapshot: &ClipboardSnapshot,
        import: &mut dyn FnMut(ImportRequest<'_>) -> bool,
    ) {
        if self.session_start.is_none()
            || self.deadline.is_some_and(|d| now > d)
            || snapshot.change_count == self.clipboard_count
        {
            return;
        }
        self.clipboard_count = snapshot.change_count;
        let marked = snapshot
            .types
            .iter()
            .any(|t| t.to_lowercase().contains("screencapture"));
        let Some(png) = snapshot.png.as_deref() else {
            return;
        };
        if !(marked || self.clipboard_expected || env.clipboard_target()) || !images.can_decode(png)
        {
            return;
        }
        self.deliver(
            vec![digest(png)],
            "system-screenshot-clipboard".to_string(),
            now,
            || import(ImportRequest::ClipboardPng(png)),
        );
    }

    /// 先落账再导入；导入失败则回滚账本。
    fn deliver(
        &mut self,
        ids: Vec<String>,
        source: String,
        now: SystemTime,
        action: impl FnOnce() -> bool,
    ) {
        if ids.iter().any(|i| self.processed.contains(i)) {
            return;
        }
        self.receipts.push(Receipt {
            identifiers: ids.clone(),
            source,
            processed_at: apple_seconds(now),
        });
        if let Err(e) = self.persist() {
            self.receipts.pop();
            self.status = format!("截图记录保存失败，未导入：{e}");
            return;
        }
        self.processed.extend(ids.iter().cloned());
        if action() {
            self.cancel();
            self.status = STATUS_DONE.to_string();
        } else {
            self.receipts.pop();
            for id in &ids {
                self.processed.remove(id);
            }
            if self.persist().is_err() {
                // 账本回滚失败：磁盘上仍记着“已处理”，暂停自动挂载并结束会话，状态说明账本不可用
                self.history_ready = false;
                self.cancel();
                self.status = STATUS_LEDGER_UNREADABLE.to_string();
            } else {
                self.status = STATUS_IMPORT_FAILED.to_string();
            }
        }
    }

    fn list_files(&self, env: &dyn ScreenshotEnvironment) -> Result<Vec<PathBuf>, String> {
        let mut all = Vec::new();
        for folder in &self.folders {
            for path in env.list_directory(folder)? {
                let hidden = path
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with('.'));
                if !hidden {
                    all.push(path);
                }
            }
        }
        Ok(all)
    }

    fn rebase(&mut self, env: &dyn ScreenshotEnvironment) -> bool {
        match self.list_files(env) {
            Ok(files) => {
                self.baseline = files.into_iter().collect();
                true
            }
            Err(e) => {
                self.status = format!("无法读取截图目录，自动挂载暂停：{e}");
                false
            }
        }
    }

    fn persist(&self) -> Result<(), String> {
        if let Some(parent) = self.ledger.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let tmp = self.ledger.with_extension("json.tmp");
        fs::write(&tmp, render_ledger(&self.receipts)).map_err(|e| e.to_string())?;
        fs::rename(&tmp, &self.ledger).map_err(|e| e.to_string())
    }
}

/// 内容键：`sha256:<小写十六进制>`。
fn digest(bytes: &[u8]) -> String {
    let hash = Sha256::digest(bytes);
    let hex: String = hash.iter().map(|b| format!("{b:02x}")).collect();
    format!("sha256:{hex}")
}

/// 解析 Swift 版格式的账本；结构不符返回 `None`。
fn parse_ledger(bytes: &[u8]) -> Option<Vec<Receipt>> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    value
        .as_array()?
        .iter()
        .map(|item| {
            let ids = item
                .get("identifiers")?
                .as_array()?
                .iter()
                .map(|v| v.as_str().map(str::to_string))
                .collect::<Option<Vec<_>>>()?;
            Some(Receipt {
                identifiers: ids,
                source: item.get("source")?.as_str()?.to_string(),
                processed_at: item.get("processedAt")?.as_f64()?,
            })
        })
        .collect()
}

/// 写出账本：键序 identifiers、source、processedAt，与 Swift 版同构。
fn render_ledger(receipts: &[Receipt]) -> String {
    let items: Vec<String> = receipts
        .iter()
        .map(|r| {
            format!(
                "{{\"identifiers\":{},\"source\":{},\"processedAt\":{}}}",
                Value::from(r.identifiers.clone()),
                Value::from(r.source.clone()),
                render_number(r.processed_at),
            )
        })
        .collect();
    format!("[{}]", items.join(","))
}

/// 账本时间（Apple 参考日期秒）转时间点，供需要显示处理时间的调用方使用。
pub fn receipt_time(seconds: f64) -> SystemTime {
    system_time_from_apple(seconds)
}

/// 数字写法与 Swift `JSONEncoder` 一致：整数值不带小数点。
fn render_number(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        serde_json::Number::from_f64(value).map_or("0".to_string(), |n| n.to_string())
    }
}

#[cfg(all(test, feature = "testing"))]
mod tests {
    use super::*;
    use crate::data_root::DataRoot;
    use crate::testing::{fake_ports, FakeImages, MemoryScreenshotEnv, TempDir};

    /// 导入失败且账本回滚也失败：必须结束会话，并显示“账本不可用”文案，而不是“可用 ⌘V 重试”。
    #[test]
    fn rollback_persist_failure_cancels_session_and_reports_ledger_unavailable() {
        let tmp = TempDir::new("shot-rollback");
        let root = DataRoot::new(tmp.path().join("root"));
        let ports = fake_ports();
        let ctx = OpenContext {
            root: &root,
            ports: &ports,
        };
        let mut rx = ScreenshotReceiver::open(&ctx).unwrap();
        let env = MemoryScreenshotEnv::default();
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1000);
        rx.begin(
            &env,
            now,
            SessionRequest {
                clipboard_requested: Some(true),
                ..SessionRequest::default()
            },
        );
        assert!(rx.session_active());
        let snapshot = ClipboardSnapshot {
            change_count: 7,
            types: vec!["public.png".into()],
            png: Some(b"\x89PNG\r\n\x1a\nAAAA".to_vec()),
        };
        let ledger = root.screenshot_ledger();
        // 导入动作里把账本路径换成目录，使回滚时的持久化失败，并返回导入失败
        rx.receive_clipboard(&env, &FakeImages::default(), now, &snapshot, &mut |_| {
            fs::remove_file(&ledger).unwrap();
            fs::create_dir(&ledger).unwrap();
            false
        });
        assert!(!rx.session_active(), "会话必须被取消");
        assert_eq!(rx.status(), STATUS_LEDGER_UNREADABLE);
    }
}
