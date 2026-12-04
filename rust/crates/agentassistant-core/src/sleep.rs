//! 永不睡眠：pmset 电源后端与切换控制器状态机（任务单 06）。
//!
//! 分两层（对应原版 `PowerService.swift` / `SleepController.swift`）：
//! - 电源后端（[`read_enabled`] / [`set_enabled`]）：经命令执行接口调用 `/usr/bin/pmset -g` 与
//!   `/usr/bin/osascript`；解析 `SleepDisabled`、识别 `(-128)` 取消、回读校验；
//! - 控制器（[`SleepController`]）：状态机（读取中/就绪/切换中/不可用）与互斥（工作中忽略新请求）。
//!   命令执行可能很慢，所以对外是“开始 → 在后台执行 → 完成”的分步接口：
//!   `begin_*` 返回可送去后台线程的 [`SleepJob`]，`SleepJob::run` 产出 [`SleepOutcome`]，
//!   再交给 `finish` 在主线程更新状态。测试可同步驱动三步。
//!
//! 命令执行接口由调用方注入；本模块不直接执行任何外部命令，因此测试与 `--e2e` 用内存实现时
//! 绝不会触达真实 pmset 写入。

use std::fmt;
use std::sync::Arc;

use crate::assistant::OpenContext;
use crate::error::CoreResult;
use crate::ports::{CommandOutput, CommandRunner};

const PMSET: &str = "/usr/bin/pmset";
const OSASCRIPT: &str = "/usr/bin/osascript";
/// 错误详情最多保留的字符数。
const DETAIL_LIMIT: usize = 2_000;

/// 电源后端错误；`Display` 即用户可见中文文案（与原版逐字一致）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PowerError {
    /// 输出里找不到合法的 `SleepDisabled` 行。
    UnreadableState,
    /// 命令失败；内容为（已截断的）命令输出。
    CommandFailed(String),
    /// 用户取消了管理员授权。
    Cancelled,
    /// 命令成功，但回读状态与请求不一致。
    VerificationFailed,
}

impl fmt::Display for PowerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PowerError::UnreadableState => {
                f.write_str("无法从系统读取 SleepDisabled 状态。请右键选择“刷新状态”重试。")
            }
            PowerError::CommandFailed(detail) => write!(f, "系统命令执行失败：\n{detail}"),
            PowerError::Cancelled => f.write_str("已取消管理员授权。"),
            PowerError::VerificationFailed => {
                f.write_str("命令已执行，但系统状态与请求不一致。请刷新状态后重试。")
            }
        }
    }
}

impl std::error::Error for PowerError {}

/// 解析 `pmset -g` 输出。输入：命令输出文本。输出：`SleepDisabled` 是否为 1；
/// 仅当某行恰好两个字段且首字段为 `SleepDisabled`、值为 `0`/`1` 才认，其他一律 `UnreadableState`。
pub fn parse_enabled(output: &str) -> Result<bool, PowerError> {
    for line in output.split([
        '\n', '\r', '\u{0B}', '\u{0C}', '\u{85}', '\u{2028}', '\u{2029}',
    ]) {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() == 2 && fields[0] == "SleepDisabled" {
            return match fields[1] {
                "1" => Ok(true),
                "0" => Ok(false),
                _ => Err(PowerError::UnreadableState),
            };
        }
    }
    Err(PowerError::UnreadableState)
}

/// 授权脚本文本（固定内容，不插值用户输入或密码）。输入：目标开关。输出：AppleScript。
pub fn authorization_script(enabled: bool) -> String {
    let value = if enabled { "1" } else { "0" };
    format!(
        "do shell script \"/usr/bin/pmset -a disablesleep {value}\" with prompt \"AgentAssistant 需要管理员权限来修改永不睡眠设置。\" with administrator privileges"
    )
}

/// 命令输出文本：标准输出与标准错误合并（原版读同一条管道）。
fn combined_text(output: &CommandOutput) -> String {
    format!("{}{}", output.stdout, output.stderr)
}

/// 去首尾空白并截到 2000 字符；空则给固定提示。
fn trim_detail(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        "命令未返回错误详情。".to_string()
    } else {
        trimmed.chars().take(DETAIL_LIMIT).collect()
    }
}

/// 执行一条命令；无法启动按命令失败处理。
fn run_command(
    runner: &dyn CommandRunner,
    program: &str,
    args: &[String],
) -> Result<CommandOutput, PowerError> {
    runner
        .run(program, args)
        .map_err(|e| PowerError::CommandFailed(trim_detail(&e.to_string())))
}

/// 读取系统“永不睡眠”。输入：命令执行器。输出：是否已开启；只调用 `/usr/bin/pmset -g`。
pub fn read_enabled(runner: &dyn CommandRunner) -> Result<bool, PowerError> {
    let result = run_command(runner, PMSET, &["-g".to_string()])?;
    if result.status != Some(0) {
        return Err(PowerError::CommandFailed(trim_detail(&combined_text(
            &result,
        ))));
    }
    parse_enabled(&combined_text(&result))
}

/// 设置系统“永不睡眠”（经 osascript 管理员授权），成功后回读校验。
/// 输出：成功；取消授权为 `Cancelled`（只调用一次命令，与系统语言无关）。
pub fn set_enabled(runner: &dyn CommandRunner, enabled: bool) -> Result<(), PowerError> {
    let args = ["-e".to_string(), authorization_script(enabled)];
    let result = run_command(runner, OSASCRIPT, &args)?;
    if result.status != Some(0) {
        let text = combined_text(&result);
        if text.trim_end().ends_with("(-128)") {
            return Err(PowerError::Cancelled);
        }
        return Err(PowerError::CommandFailed(trim_detail(&text)));
    }
    if read_enabled(runner)? != enabled {
        return Err(PowerError::VerificationFailed);
    }
    Ok(())
}

/// 控制器状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SleepState {
    /// 启动后尚未读到系统状态。
    Loading,
    /// 已读到系统状态。
    Ready(bool),
    /// 正在切换；`previous` 为切换前已知的状态。
    Changing { previous: Option<bool> },
    /// 读取失败；内容为用户可见的错误文案。
    Unavailable(String),
}

impl SleepState {
    /// 已知的开关状态；读取中/不可用时为 `None`。
    pub fn enabled(&self) -> Option<bool> {
        match self {
            SleepState::Ready(value) => Some(*value),
            SleepState::Changing { previous } => *previous,
            _ => None,
        }
    }

    /// 菜单状态行标题。
    pub fn title(&self) -> &'static str {
        match self {
            SleepState::Loading => "正在读取系统状态…",
            SleepState::Ready(true) => "永不睡眠：已开启",
            SleepState::Ready(false) => "永不睡眠：已关闭",
            SleepState::Changing { .. } => "正在切换睡眠设置…",
            SleepState::Unavailable(_) => "永不睡眠：状态未知",
        }
    }
}

/// 状态行默认提示。
const DEFAULT_TOOLTIP: &str =
    "系统睡眠开关；退出 AgentAssistant 后保留当前设置。切换时需要管理员授权。";

/// 一次要在后台线程执行的操作种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SleepOperation {
    Refresh,
    Toggle,
}

/// 可送去后台线程的任务：持有命令执行器，不借用控制器。
pub struct SleepJob {
    runner: Arc<dyn CommandRunner>,
    operation: SleepOperation,
}

/// 后台任务的结果，回到主线程后交给控制器的 `finish`。
#[derive(Debug)]
pub enum SleepOutcome {
    /// 刷新结果。
    Refreshed(Result<bool, PowerError>),
    /// 切换结果：`result` 为操作本身；失败时 `actual` 为随后回读到的真实状态。
    Toggled {
        result: Result<bool, PowerError>,
        actual: Option<Result<bool, PowerError>>,
    },
}

impl SleepJob {
    /// 执行命令（阻塞）。输出：结果。切换：先重读再写取反值（别的程序可能已改过），
    /// 失败则回读真实值。
    pub fn run(self) -> SleepOutcome {
        let runner = &*self.runner;
        match self.operation {
            SleepOperation::Refresh => SleepOutcome::Refreshed(read_enabled(runner)),
            SleepOperation::Toggle => {
                let result = read_enabled(runner).and_then(|current| {
                    let requested = !current;
                    set_enabled(runner, requested).map(|()| requested)
                });
                let actual = result.is_err().then(|| read_enabled(runner));
                SleepOutcome::Toggled { result, actual }
            }
        }
    }
}

/// 永不睡眠控制器：状态机与互斥。
#[derive(Debug)]
pub struct SleepController {
    state: SleepState,
    working: bool,
}

impl Default for SleepController {
    fn default() -> Self {
        Self {
            state: SleepState::Loading,
            working: false,
        }
    }
}

impl SleepController {
    /// 打开时无持久化数据（系统电源设置由 pmset 持久化）。
    pub(crate) fn open(_ctx: &OpenContext<'_>) -> CoreResult<Self> {
        Ok(Self::default())
    }

    pub fn state(&self) -> &SleepState {
        &self.state
    }

    /// 是否有操作正在进行（此时新请求被忽略）。
    pub fn is_working(&self) -> bool {
        self.working
    }

    /// 状态行提示：不可用时为错误文案，否则为固定说明。
    pub fn tooltip(&self) -> String {
        match &self.state {
            SleepState::Unavailable(message) => message.clone(),
            _ => DEFAULT_TOOLTIP.to_string(),
        }
    }

    /// 开关项标题。
    pub fn toggle_title(&self) -> &'static str {
        if self.state.enabled() == Some(true) {
            "关闭永不睡眠"
        } else {
            "开启永不睡眠"
        }
    }

    /// 开始刷新。工作中返回 `None`（忽略请求，不产生重叠命令）。
    pub fn begin_refresh(&mut self, runner: Arc<dyn CommandRunner>) -> Option<SleepJob> {
        self.begin(runner, SleepOperation::Refresh)
    }

    /// 开始切换。工作中返回 `None`。
    pub fn begin_toggle(&mut self, runner: Arc<dyn CommandRunner>) -> Option<SleepJob> {
        let job = self.begin(runner, SleepOperation::Toggle)?;
        self.state = SleepState::Changing {
            previous: self.state.enabled(),
        };
        Some(job)
    }

    fn begin(
        &mut self,
        runner: Arc<dyn CommandRunner>,
        operation: SleepOperation,
    ) -> Option<SleepJob> {
        if self.working {
            return None;
        }
        self.working = true;
        Some(SleepJob { runner, operation })
    }

    /// 完成操作并更新状态。输出：需要弹给用户的错误文案（取消不报错；读取失败只体现在“状态未知”）。
    pub fn finish(&mut self, outcome: SleepOutcome) -> Option<String> {
        self.working = false;
        match outcome {
            SleepOutcome::Refreshed(result) => {
                self.state = match result {
                    Ok(enabled) => SleepState::Ready(enabled),
                    Err(error) => SleepState::Unavailable(error.to_string()),
                };
                None
            }
            SleepOutcome::Toggled { result, actual } => match result {
                Ok(enabled) => {
                    self.state = SleepState::Ready(enabled);
                    None
                }
                Err(error) => {
                    // 失败的写入仍可能已改变系统设置：显示观测到的真实状态。
                    self.state = match actual {
                        Some(Ok(enabled)) => SleepState::Ready(enabled),
                        Some(Err(e)) => SleepState::Unavailable(e.to_string()),
                        None => SleepState::Unavailable(error.to_string()),
                    };
                    (error != PowerError::Cancelled).then(|| error.to_string())
                }
            },
        }
    }
}
