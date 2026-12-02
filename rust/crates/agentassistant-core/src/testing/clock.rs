//! 可控时钟：初始为固定时刻，可设置或推进。

use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::ports::Clock;

/// 可控时钟。默认时刻为 2026-11-14 10:15:00 UTC（Unix 1_794_651_300 秒）。
#[derive(Debug)]
pub struct FakeClock {
    now: Mutex<SystemTime>,
    offset_secs: Mutex<i64>,
}

impl Default for FakeClock {
    fn default() -> Self {
        Self::at(UNIX_EPOCH + Duration::from_secs(1_794_651_300))
    }
}

impl FakeClock {
    /// 以给定时刻创建。
    pub fn at(now: SystemTime) -> Self {
        Self {
            now: Mutex::new(now),
            offset_secs: Mutex::new(0),
        }
    }

    /// 设置本地时区相对 UTC 的偏移秒数（默认 0）。
    pub fn set_utc_offset_secs(&self, secs: i64) {
        *self.offset_secs.lock().unwrap() = secs;
    }

    /// 把时钟设为给定时刻。
    pub fn set(&self, now: SystemTime) {
        *self.now.lock().unwrap() = now;
    }

    /// 把时钟向后推进给定时长。
    pub fn advance(&self, by: Duration) {
        *self.now.lock().unwrap() += by;
    }
}

impl Clock for FakeClock {
    fn now(&self) -> SystemTime {
        *self.now.lock().unwrap()
    }

    fn utc_offset_secs(&self, _at: SystemTime) -> i64 {
        *self.offset_secs.lock().unwrap()
    }
}
