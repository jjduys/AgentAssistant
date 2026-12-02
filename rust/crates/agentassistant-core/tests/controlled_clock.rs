//! 测试支撑·受控时钟：跟随内层时钟、冻结后只随推进前进、恢复后不回退、时区偏移取内层。

use std::sync::Arc;
use std::time::Duration;

use agentassistant_core::ports::Clock;
use agentassistant_core::testing::{ControlledClock, FakeClock};

fn fixture() -> (Arc<FakeClock>, ControlledClock) {
    let inner = Arc::new(FakeClock::default());
    let clock = ControlledClock::new(inner.clone());
    (inner, clock)
}

#[test]
fn follows_inner_clock_while_running() {
    let (inner, clock) = fixture();
    let start = clock.now();
    inner.advance(Duration::from_secs(5));
    assert_eq!(clock.now(), start + Duration::from_secs(5));
    clock.advance(Duration::from_secs(3));
    assert_eq!(clock.now(), start + Duration::from_secs(8));
}

#[test]
fn frozen_clock_moves_only_when_advanced() {
    let (inner, clock) = fixture();
    let start = clock.now();
    clock.freeze();
    inner.advance(Duration::from_secs(60));
    assert_eq!(clock.now(), start, "冻结后内层时钟走动不影响读数");
    clock.advance(Duration::from_millis(2900));
    assert_eq!(clock.now(), start + Duration::from_millis(2900));
}

#[test]
fn resume_continues_from_frozen_reading_without_going_back() {
    let (inner, clock) = fixture();
    let start = clock.now();
    clock.freeze();
    inner.advance(Duration::from_secs(60));
    clock.advance(Duration::from_secs(3));
    clock.resume();
    assert_eq!(clock.now(), start + Duration::from_secs(3));
    inner.advance(Duration::from_secs(1));
    assert_eq!(clock.now(), start + Duration::from_secs(4));
}

#[test]
fn utc_offset_comes_from_inner_clock() {
    let (inner, clock) = fixture();
    inner.set_utc_offset_secs(8 * 3600);
    assert_eq!(clock.utc_offset_secs(clock.now()), 8 * 3600);
}

#[test]
fn realign_returns_to_inner_clock_even_when_ahead_or_frozen() {
    let (inner, clock) = fixture();
    clock.freeze();
    clock.advance(Duration::from_secs(30));
    assert!(clock.now() > inner.now(), "推进后应领先内层时钟");
    clock.realign();
    assert_eq!(clock.now(), inner.now(), "对齐后读数应等于内层时钟");
    inner.advance(Duration::from_secs(2));
    assert_eq!(clock.now(), inner.now(), "对齐后应继续跟随内层时钟运行");
}
