//! 数据根（DataRoot）：Rust 版全部持久化数据的根目录及其派生路径（ADR 0002）。
//!
//! 解析顺序：启动参数 `--data-dir <路径>` > 环境变量 `AGENTASSISTANT_RS_HOME` > 平台默认。
//! 本模块不读取进程参数或环境变量，调用方（外壳）把取到的值传进来，便于测试。

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use crate::error::{CoreError, CoreResult};

/// 环境变量名：把数据根指到任意位置（用户故事 70）。
pub const DATA_ROOT_ENV: &str = "AGENTASSISTANT_RS_HOME";
/// 平台默认数据根的目录名。
pub const APP_DIR_NAME: &str = "AgentAssistantRS";

/// 数据根目录。只描述路径，不触碰文件系统。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataRoot {
    path: PathBuf,
}

impl DataRoot {
    /// 直接以给定目录作为数据根（测试与外壳已确定路径时使用）。
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// 按优先级解析数据根。
    ///
    /// 输入：`cli` 为 `--data-dir` 的值；`env` 为 `AGENTASSISTANT_RS_HOME` 的值（空串视为未设置）；
    /// `home` 为用户主目录，用于计算平台默认。
    /// 输出：数据根；三者都缺失时返回业务错误。
    pub fn resolve(
        cli: Option<&Path>,
        env: Option<&OsStr>,
        home: Option<&Path>,
    ) -> CoreResult<Self> {
        if let Some(cli) = cli.filter(|p| !p.as_os_str().is_empty()) {
            return Ok(Self::new(cli.to_path_buf()));
        }
        if let Some(env) = env.filter(|v| !v.is_empty()) {
            return Ok(Self::new(PathBuf::from(env)));
        }
        home.map(|home| Self::new(platform_default(home)))
            .ok_or_else(|| {
                CoreError::user("无法确定数据目录：未指定 --data-dir，也找不到用户主目录。")
            })
    }

    /// 数据根目录本身。
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 存储目录：`<根>/Files`，平铺保存全部托管文件及其隐藏记录。
    pub fn files_dir(&self) -> PathBuf {
        self.path.join("Files")
    }

    /// 截图账本：`<根>/screenshot-history.json`。
    pub fn screenshot_ledger(&self) -> PathBuf {
        self.path.join("screenshot-history.json")
    }

    /// 设置文件：`<根>/settings.json`。
    pub fn settings_file(&self) -> PathBuf {
        self.path.join("settings.json")
    }
}

/// 平台默认数据根。输入：用户主目录；输出：该平台约定的应用数据目录。
fn platform_default(home: &Path) -> PathBuf {
    if cfg!(target_os = "macos") {
        home.join("Library/Application Support").join(APP_DIR_NAME)
    } else if cfg!(target_os = "windows") {
        home.join("AppData/Roaming").join(APP_DIR_NAME)
    } else {
        home.join(".local/share").join(APP_DIR_NAME)
    }
}
