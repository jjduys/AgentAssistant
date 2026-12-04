//! 启动参数：`--data-dir <路径>`（或 `--data-dir=<路径>`）、`--show`、`--trace-input <日志文件>`、`--e2e`、`--e2e-quit`、
//! `--e2e-hold-hotkey`（后三个只在 `e2e` feature 构建里存在）。
//! 未识别的参数忽略（LaunchServices 可能附带 `-psn_…` 等参数）。

use std::ffi::OsString;
use std::path::PathBuf;

use agentassistant_core::data_root::DATA_ROOT_ENV;
use agentassistant_core::{CoreResult, DataRoot};

/// 解析后的启动参数。
#[derive(Debug, Clone, Default)]
pub struct LaunchOptions {
    /// `--data-dir` 指定的数据根。
    pub data_dir: Option<PathBuf>,
    /// `--show`：启动完成即展开吊栏。
    pub show: bool,
    /// `--trace-input <日志文件>`：开启输入诊断追踪，写到给定文件（见 `input_trace.rs`）；不给则关闭。
    pub trace_input: Option<PathBuf>,
    /// `--e2e`：运行端到端测试后退出。只在 `e2e` feature 构建里存在；正式构建忽略该参数。
    #[cfg(feature = "e2e")]
    pub e2e: bool,
    /// `--e2e-quit`：e2e 的“经右键菜单真实退出”模式（隐含 `--e2e`），由外层脚本判定进程是否按时退出。
    #[cfg(feature = "e2e")]
    pub e2e_quit: bool,
    /// `--e2e-hold-hotkey`：e2e 的“占用者”子进程——用自己的管理器占住一个测试专用组合，
    /// 供 e2e 断言试注册把被其他注册者占用的组合判为占用（见 `e2e::hotkey_probe`）。不装配 App。
    #[cfg(feature = "e2e")]
    pub e2e_hold_hotkey: bool,
}

impl LaunchOptions {
    /// 输入：去掉程序名后的参数。输出：启动参数；`--data-dir`、`--trace-input` 缺值时报错。
    pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Self, String> {
        let mut opts = Self::default();
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            let text = arg.to_string_lossy();
            if text == "--data-dir" {
                let value = args.next().ok_or("--data-dir 需要一个目录参数")?;
                opts.data_dir = Some(PathBuf::from(value));
            } else if let Some(value) = text.strip_prefix("--data-dir=") {
                opts.data_dir = Some(PathBuf::from(value));
            } else if text == "--show" {
                opts.show = true;
            } else if text == "--trace-input" {
                let value = args.next().ok_or("--trace-input 需要一个日志文件路径")?;
                opts.trace_input = Some(PathBuf::from(value));
            } else if let Some(value) = text.strip_prefix("--trace-input=") {
                opts.trace_input = Some(PathBuf::from(value));
            }
            #[cfg(feature = "e2e")]
            if text == "--e2e" {
                opts.e2e = true;
            } else if text == "--e2e-quit" {
                opts.e2e = true;
                opts.e2e_quit = true;
            } else if text == "--e2e-hold-hotkey" {
                opts.e2e_hold_hotkey = true;
            }
        }
        Ok(opts)
    }

    /// 普通模式的数据根：`--data-dir` > `AGENTASSISTANT_RS_HOME` > `~/Library/Application Support/AgentAssistantRS`。
    pub fn resolve_data_root(&self) -> CoreResult<DataRoot> {
        let env = std::env::var_os(DATA_ROOT_ENV);
        let home = std::env::var_os("HOME").map(PathBuf::from);
        DataRoot::resolve(self.data_dir.as_deref(), env.as_deref(), home.as_deref())
    }
}
