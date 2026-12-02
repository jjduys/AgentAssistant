//! 可控时钟：初始为固定时刻，可设置或推进。

use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::ports::Clock;

/// 可控时钟。默认时刻为 2026-11-15 10:15:00 UTC（Unix 1_794_651_300 秒）。
#[derive(Debug)]
pub struct FakeClock {
    now: Mutex<SystemTime>,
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
        }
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
}
