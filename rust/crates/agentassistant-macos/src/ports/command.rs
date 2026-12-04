//! 命令执行接口的真实实现：`std::process::Command`（任务单 06 使用；可在后台线程调用）。

use std::io;
use std::process::Command;

use agentassistant_core::ports::{CommandOutput, CommandRunner};

/// 以子进程执行命令。
pub struct ProcessCommands;

impl CommandRunner for ProcessCommands {
    fn run(&self, program: &str, args: &[String]) -> io::Result<CommandOutput> {
        let output = Command::new(program).args(args).output()?;
        Ok(CommandOutput {
            status: output.status.code(),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }
}

#[cfg(feature = "e2e")]
thread_local! {
    static E2E_POWER: agentassistant_core::testing::MemoryPmset = agentassistant_core::testing::MemoryPmset::default();
}

#[cfg(feature = "e2e")]
/// e2e 用的内存 pmset 后端（线程局部单例，克隆体共享状态）：装配时注入核心，
/// 场景里取同一份来“从外部”改动系统设置。
pub fn e2e_power() -> agentassistant_core::testing::MemoryPmset {
    E2E_POWER.with(Clone::clone)
}
