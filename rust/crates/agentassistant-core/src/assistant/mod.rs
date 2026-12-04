//! 应用门面（Assistant）——核心测试接缝。
//!
//! 外壳只通过它使用核心：用户动作 / 系统事件进，状态出。
//!
//! 文件布局（每个任务单只改自己的文件，见 `rust/docs/architecture.md`）：
//! - `mod.rs`（本文件）：结构体与打开流程。各功能状态字段已预留，任务单只改对应功能模块里
//!   `open()` 的实现，不需要改这里；
//! - `shelf.rs`（01/02）吊栏卡片；`files.rs`（03）添加文件；`documents.rs`（04）打开/保存/移出；
//!   `trigger.rs`（05）触发角与自动收起；`sleep.rs`（06）永不睡眠；`clipboard.rs`（07）剪贴板历史；
//!   `settings.rs`（08）设置；`screenshot.rs`（09）截图接收；`about.rs`（10）关于信息。
//!   每个文件写一个 `impl Assistant { ... }` 块。

mod about;
mod clipboard;
mod documents;
mod files;
mod screenshot;
mod settings;
mod shelf;
mod sleep;
mod trigger;

pub use crate::clipboard::{ClipboardEntry, ClipboardSnapshot};
pub use about::{AboutInfo, HotkeyAvailability};
pub use documents::OpenTarget;
pub use files::{AddReport, PasteContent, NOTHING_TO_ADD_MESSAGE};
pub use settings::{SHORTCUT_CONFLICT_MESSAGE, SHORTCUT_INVALID_MESSAGE, SHORTCUT_TAKEN_MESSAGE};
pub use trigger::{PointerSample, ShelfSignal};

use crate::data_root::DataRoot;
use crate::error::CoreResult;
use crate::ports::Ports;
use crate::{
    clipboard as clip, screenshot as shot, settings as conf, shelf_policy, sleep as power, store,
};

/// 各功能模块 `open()` 收到的上下文：数据根与系统接口。
pub struct OpenContext<'a> {
    pub root: &'a DataRoot,
    pub ports: &'a Ports,
}

/// 核心门面。只能在单线程（外壳主线程）上使用；需要后台执行的部分由各功能模块
/// 提供“开始 → 完成”的分步接口（见规格“永不睡眠”）。
pub struct Assistant {
    pub(crate) root: DataRoot,
    #[allow(dead_code)] // 由后续任务（02 起）读取
    pub(crate) ports: Ports,
    pub(crate) settings: conf::SettingsState,
    pub(crate) store: store::Store,
    #[allow(dead_code)] // 任务单 02/05 接入
    pub(crate) shelf: shelf_policy::ShelfState,
    pub(crate) clipboard: clip::ClipboardHistory,
    #[allow(dead_code)] // 任务单 09 接入
    pub(crate) screenshot: shot::ScreenshotReceiver,
    #[allow(dead_code)] // 任务单 06 接入
    pub(crate) sleep: power::SleepController,
}

impl Assistant {
    /// 以给定数据根打开核心。
    ///
    /// 输入：数据根（不要求已存在）与系统接口。
    /// 输出：门面；存储目录无法创建、或某功能的持久化数据损坏到无法打开时返回错误
    /// （外壳应弹窗并退出，见行为清单 `App.swift:34`）。
    pub fn open(root: DataRoot, ports: Ports) -> CoreResult<Self> {
        let ctx = OpenContext {
            root: &root,
            ports: &ports,
        };
        let settings = conf::SettingsState::open(&ctx)?;
        let store = store::Store::open(&ctx)?;
        let shelf = shelf_policy::ShelfState::open(&ctx)?;
        let clipboard = clip::ClipboardHistory::open(&ctx)?;
        let screenshot = shot::ScreenshotReceiver::open(&ctx)?;
        let sleep = power::SleepController::open(&ctx)?;
        let mut assistant = Self {
            root,
            ports,
            settings,
            store,
            shelf,
            clipboard,
            screenshot,
            sleep,
        };
        // 把已加载的设置（触发角、保留天数、记录开关）下发给各功能。
        assistant.sync_loaded_settings();
        Ok(assistant)
    }

    /// 当前数据根。
    pub fn data_root(&self) -> &DataRoot {
        &self.root
    }
}
