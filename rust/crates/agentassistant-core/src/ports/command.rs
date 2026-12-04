//! 命令执行接口：永不睡眠经它调用 `/usr/bin/pmset` 与 `/usr/bin/osascript`（签名归属任务单 06）。
//! 实现可能在后台线程被调用，因此要求 `Send + Sync`。

use std::io;

/// 一次命令执行的结果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandOutput {
    /// 退出码；被信号终止时为 `None`。
    pub status: Option<i32>,
    /// 标准输出（按 UTF-8 宽松解码）。
    pub stdout: String,
    /// 标准错误（按 UTF-8 宽松解码）。
    pub stderr: String,
}

/// 外部命令执行器。
pub trait CommandRunner: Send + Sync {
    /// 输入：可执行文件绝对路径与参数。输出：执行结果；无法启动进程时返回 I/O 错误。
    fn run(&self, program: &str, args: &[String]) -> io::Result<CommandOutput>;
}
