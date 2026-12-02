//! 时钟接口的 macOS 实现：墙钟取标准库，本地时区偏移取系统时区（含夏令时），
//! 用于生成 `便签-yyyyMMdd-HHmmss.md` 这类本地时间戳文件名（任务单 03）。

use std::time::{SystemTime, UNIX_EPOCH};

use agentassistant_core::ports::Clock;
use objc2_foundation::{NSDate, NSTimeZone};

/// 系统时钟。
pub struct LocalClock;

impl Clock for LocalClock {
    fn now(&self) -> SystemTime {
        SystemTime::now()
    }

    /// 输入：时间点。输出：系统当前时区在该时刻相对 UTC 的偏移秒数。
    fn utc_offset_secs(&self, at: SystemTime) -> i64 {
        let unix = match at.duration_since(UNIX_EPOCH) {
            Ok(d) => d.as_secs_f64(),
            Err(e) => -e.duration().as_secs_f64(),
        };
        let date = NSDate::dateWithTimeIntervalSince1970(unix);
        NSTimeZone::localTimeZone().secondsFromGMTForDate(&date) as i64
    }
}
