//! 时钟接口：核心不直接调用 `SystemTime::now()`，以便测试控制时间。

use std::time::SystemTime;

/// 当前时间来源。
pub trait Clock: Send + Sync {
    /// 输出：当前墙钟时间。
    fn now(&self) -> SystemTime;
}

/// 真实系统时钟（纯标准库实现，各平台通用）。
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> SystemTime {
        SystemTime::now()
    }
}
