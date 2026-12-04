//! 脚本化命令执行：按顺序返回预置结果并记录每次调用（任务单 06 可扩充）。

use std::collections::VecDeque;
use std::io;
use std::sync::Mutex;

use crate::ports::{CommandOutput, CommandRunner};

/// 脚本化命令执行器。预置结果耗尽后返回 I/O 错误。
#[derive(Debug, Default)]
pub struct ScriptedCommands {
    replies: Mutex<VecDeque<io::Result<CommandOutput>>>,
    calls: Mutex<Vec<(String, Vec<String>)>>,
}

impl ScriptedCommands {
    /// 追加一个下次调用要返回的结果。
    pub fn push_reply(&self, reply: io::Result<CommandOutput>) {
        self.replies.lock().unwrap().push_back(reply);
    }

    /// 迄今为止的调用（程序路径与参数）。
    pub fn calls(&self) -> Vec<(String, Vec<String>)> {
        self.calls.lock().unwrap().clone()
    }
}

impl CommandRunner for ScriptedCommands {
    fn run(&self, program: &str, args: &[String]) -> io::Result<CommandOutput> {
        self.calls
            .lock()
            .unwrap()
            .push((program.to_string(), args.to_vec()));
        self.replies
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| Err(io::Error::other("ScriptedCommands：没有预置结果")))
    }
}

/// 内存版 pmset 后端：模拟 `pmset -g` 读取与 osascript 授权写入，状态可由测试“从外部”改动。
/// `--e2e` 用它代替真实命令，绝不触达真实 pmset。克隆体共享同一份状态。
#[derive(Debug, Clone, Default)]
pub struct MemoryPmset {
    enabled: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl MemoryPmset {
    /// 模拟别的程序（如终端）改变系统设置。
    pub fn set_externally(&self, enabled: bool) {
        self.enabled
            .store(enabled, std::sync::atomic::Ordering::SeqCst);
    }

    /// 当前内存里的系统设置。
    pub fn is_enabled(&self) -> bool {
        self.enabled.load(std::sync::atomic::Ordering::SeqCst)
    }
}

impl CommandRunner for MemoryPmset {
    fn run(&self, program: &str, args: &[String]) -> io::Result<CommandOutput> {
        let ok = |stdout: String| {
            Ok(CommandOutput {
                status: Some(0),
                stdout,
                stderr: String::new(),
            })
        };
        match program {
            "/usr/bin/pmset" if args == ["-g"] => ok(format!(
                "SleepDisabled\t\t{}\n",
                u8::from(self.is_enabled())
            )),
            "/usr/bin/osascript" => {
                let script = args.get(1).map(String::as_str).unwrap_or_default();
                if script.contains("disablesleep 1") {
                    self.set_externally(true);
                } else if script.contains("disablesleep 0") {
                    self.set_externally(false);
                }
                ok(String::new())
            }
            _ => Err(io::Error::other(format!("MemoryPmset：不支持 {program}"))),
        }
    }
}
