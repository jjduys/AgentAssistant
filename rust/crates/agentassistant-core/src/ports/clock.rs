//! 时钟接口：核心不直接调用 `SystemTime::now()`，以便测试控制时间。

use std::time::SystemTime;

/// 当前时间来源。
pub trait Clock: Send + Sync {
    /// 输出：当前墙钟时间。
    fn now(&self) -> SystemTime;

    /// 输入：时间点。输出：本地时区相对 UTC 的偏移秒数（东区为正），用于生成本地时间戳文件名
    /// （`便签-yyyyMMdd-HHmmss.md`）。默认 0（UTC）；外壳的真实时钟按系统时区覆盖。
    fn utc_offset_secs(&self, _at: SystemTime) -> i64 {
        0
    }
}

/// 真实系统时钟（纯标准库实现，各平台通用）。
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> SystemTime {
        SystemTime::now()
    }
}
