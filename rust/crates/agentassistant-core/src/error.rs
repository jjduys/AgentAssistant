//! 核心统一错误类型。
//!
//! 设计：大多数失败最终要以中文文案弹给用户（如“不支持这个文件：<名>”），因此只分两类：
//! - [`CoreError::User`]：业务规则拒绝，文案即用户可见的提示，外壳原样显示；
//! - [`CoreError::Io`]：文件系统失败，带一句中文上下文说明在做什么。
//!
//! 后续任务优先复用这两类，不必为每种业务错误加变体。

use std::fmt;
use std::io;

/// 核心对外返回的错误。`Display` 输出即用户可见文案。
#[derive(Debug)]
pub enum CoreError {
    /// 业务规则拒绝；字符串为完整的用户可见文案。
    User(String),
    /// 文件读写失败；`context` 为中文的动作说明（如“无法创建存储目录 /x/Files”）。
    Io { context: String, source: io::Error },
}

impl CoreError {
    /// 构造业务错误。输入：用户可见文案。
    pub fn user(message: impl Into<String>) -> Self {
        CoreError::User(message.into())
    }

    /// 构造带上下文的 I/O 错误。输入：动作说明与底层错误。
    pub fn io(context: impl Into<String>, source: io::Error) -> Self {
        CoreError::Io {
            context: context.into(),
            source,
        }
    }
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CoreError::User(message) => f.write_str(message),
            CoreError::Io { context, source } => write!(f, "{context}：{source}"),
        }
    }
}

impl std::error::Error for CoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            CoreError::User(_) => None,
            CoreError::Io { source, .. } => Some(source),
        }
    }
}

/// 核心内通用结果类型。
pub type CoreResult<T> = Result<T, CoreError>;
