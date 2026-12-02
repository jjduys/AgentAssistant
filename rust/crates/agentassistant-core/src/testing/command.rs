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
