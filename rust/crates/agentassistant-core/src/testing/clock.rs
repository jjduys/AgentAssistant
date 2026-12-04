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

/// 可冻结、可推进的真实时钟（外壳 `--e2e` 用）：平时跟随内层时钟走，
/// 冻结后停在冻结时刻，只随 [`ControlledClock::advance`] 前进；恢复后从停住的时刻继续走（不回退）。
/// 让依赖时间的场景（自动收起 3 秒倒计时）不受机器负载影响，也不用真实等待。
pub struct ControlledClock {
    inner: std::sync::Arc<dyn Clock>,
    state: Mutex<ClockState>,
}

/// 运行：`now = anchor + (内层现在 - inner_anchor)`；冻结：`now = at`。
#[derive(Debug, Clone, Copy)]
enum ClockState {
    Running {
        anchor: SystemTime,
        inner_anchor: SystemTime,
    },
    Frozen {
        at: SystemTime,
    },
}

impl ControlledClock {
    /// 输入：内层（真实）时钟。输出：跟随内层时钟运行的受控时钟。
    pub fn new(inner: std::sync::Arc<dyn Clock>) -> Self {
        let now = inner.now();
        Self {
            inner,
            state: Mutex::new(ClockState::Running {
                anchor: now,
                inner_anchor: now,
            }),
        }
    }

    /// 冻结在当前时刻。
    pub fn freeze(&self) {
        let at = self.now();
        *self.state.lock().unwrap() = ClockState::Frozen { at };
    }

    /// 从当前读数继续跟随内层时钟运行。
    pub fn resume(&self) {
        let anchor = self.now();
        *self.state.lock().unwrap() = ClockState::Running {
            anchor,
            inner_anchor: self.inner.now(),
        };
    }

    /// 对齐回内层（真实）时钟并继续跟随运行：丢弃此前所有冻结与推进的偏移（读数可能因此回退）。
    /// 外壳 e2e 在每个场景开始前调用，消除场景之间的时钟顺序依赖。
    pub fn realign(&self) {
        let now = self.inner.now();
        *self.state.lock().unwrap() = ClockState::Running {
            anchor: now,
            inner_anchor: now,
        };
    }

    /// 向后推进给定时长（冻结与运行状态均可）。
    pub fn advance(&self, by: Duration) {
        match &mut *self.state.lock().unwrap() {
            ClockState::Running { anchor, .. } => *anchor += by,
            ClockState::Frozen { at } => *at += by,
        }
    }
}

impl Clock for ControlledClock {
    fn now(&self) -> SystemTime {
        match *self.state.lock().unwrap() {
            ClockState::Running {
                anchor,
                inner_anchor,
            } => {
                anchor
                    + self
                        .inner
                        .now()
                        .duration_since(inner_anchor)
                        .unwrap_or_default()
            }
            ClockState::Frozen { at } => at,
        }
    }

    fn utc_offset_secs(&self, at: SystemTime) -> i64 {
        self.inner.utc_offset_secs(at)
    }
}
