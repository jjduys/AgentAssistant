//! 门面·触发角与自动收起：触发角几何（两屏含负坐标）、只在“从外部进入”所选角时展开、
//! 被阻止/按键/已可见时不触发，以及自动收起时钟（悬停保持、2.9 秒不收、3 秒收、重新进入取消、
//! 拖拽保持、拖拽在外部结束后重新计时）。

use std::sync::Arc;
use std::time::Duration;

use agentassistant_core::assistant::{PointerSample, ShelfSignal};
use agentassistant_core::shelf_policy::{Point, Rect, TriggerCorner};
use agentassistant_core::testing::{fake_ports, FakeClock, TempDir};
use agentassistant_core::{Assistant, DataRoot};

/// 主屏 1440×900 在原点；副屏 1920×1080 在主屏左侧且整体偏下（负 x、负 y）。
fn screens() -> Vec<Rect> {
    vec![
        Rect {
            x: 0.0,
            y: 0.0,
            width: 1440.0,
            height: 900.0,
        },
        Rect {
            x: -1920.0,
            y: -180.0,
            width: 1920.0,
            height: 1080.0,
        },
    ]
}

fn at(x: f64, y: f64) -> Point {
    Point { x, y }
}

struct Fixture {
    _tmp: TempDir,
    clock: Arc<FakeClock>,
    assistant: Assistant,
    shelf: Rect,
}

impl Fixture {
    fn new(corner: TriggerCorner) -> Self {
        let tmp = TempDir::new("trigger");
        let clock = Arc::new(FakeClock::default());
        let mut ports = fake_ports();
        ports.clock = clock.clone();
        let mut assistant =
            Assistant::open(DataRoot::new(tmp.path().to_path_buf()), ports).unwrap();
        assistant.set_trigger_corner(corner);
        // 吊栏位置：由核心按触发角算出，贴在主屏上缘。
        let shelf = assistant.shelf_frame(screens()[0]);
        Self {
            _tmp: tmp,
            clock,
            assistant,
            shelf,
        }
    }

    fn sample(&mut self, pointer: Point, visible: bool) -> ShelfSignal {
        self.assistant.sample_pointer(&PointerSample {
            pointer,
            screens: screens(),
            shelf_frame: visible.then_some(self.shelf),
            mouse_down: false,
            trigger_blocked: false,
            dismissal_paused: false,
        })
    }

    fn advance(&self, seconds: f64) {
        self.clock.advance(Duration::from_secs_f64(seconds));
    }
}

// —— 触发角几何 ——

#[test]
fn 所选角在任一屏幕触发() {
    let mut f = Fixture::new(TriggerCorner::TopLeft);
    // 主屏左上角：frame 上边界 900，触发区 y∈[868,900)、x∈[0,32)。
    assert_eq!(
        f.sample(at(5.0, 895.0), false),
        ShelfSignal::Show { screen: 0 }
    );
    f.sample(at(700.0, 450.0), false);
    // 副屏左上角：x 从 -1920 起，上边界 900。
    assert_eq!(
        f.sample(at(-1915.0, 895.0), false),
        ShelfSignal::Show { screen: 1 }
    );
}

#[test]
fn 四个角各自只在自己的位置触发() {
    for corner in TriggerCorner::ALL {
        let mut f = Fixture::new(corner);
        let spots = [
            (TriggerCorner::TopLeft, at(5.0, 895.0)),
            (TriggerCorner::TopRight, at(1435.0, 895.0)),
            (TriggerCorner::BottomLeft, at(5.0, 5.0)),
            (TriggerCorner::BottomRight, at(1435.0, 5.0)),
        ];
        for (spot_corner, point) in spots {
            // 先移到屏幕中部，保证每次都是“从外部进入”。
            f.sample(at(700.0, 450.0), false);
            let signal = f.sample(point, false);
            if spot_corner == corner {
                assert_eq!(signal, ShelfSignal::Show { screen: 0 }, "{corner:?}");
            } else {
                assert_eq!(
                    signal,
                    ShelfSignal::None,
                    "{corner:?} 不应在 {spot_corner:?} 触发"
                );
            }
        }
    }
}

#[test]
fn 菜单栏中部与触发区外不触发() {
    let mut f = Fixture::new(TriggerCorner::TopLeft);
    assert_eq!(f.sample(at(720.0, 895.0), false), ShelfSignal::None);
    // 刚好在 32 点之外。
    assert_eq!(f.sample(at(40.0, 895.0), false), ShelfSignal::None);
    assert_eq!(f.sample(at(5.0, 860.0), false), ShelfSignal::None);
}

#[test]
fn 吊栏位置落在所在屏幕可见区内() {
    let visible = Rect {
        x: 0.0,
        y: 0.0,
        width: 1440.0,
        height: 875.0,
    };
    for corner in TriggerCorner::ALL {
        let frame = corner.shelf_frame(visible);
        assert!(visible.contains_rect(&frame), "{corner:?}: {frame:?}");
    }
}

// —— 触发条件 ——

#[test]
fn 停在角里不重复触发_离开再进入才触发() {
    let mut f = Fixture::new(TriggerCorner::TopLeft);
    assert_eq!(
        f.sample(at(5.0, 895.0), false),
        ShelfSignal::Show { screen: 0 }
    );
    // 吊栏被手动收起后指针仍停在角里：不是“进入”，不触发。
    assert_eq!(f.sample(at(6.0, 895.0), false), ShelfSignal::None);
    f.sample(at(700.0, 450.0), false);
    assert_eq!(
        f.sample(at(5.0, 895.0), false),
        ShelfSignal::Show { screen: 0 }
    );
}

#[test]
fn 被阻止_按着鼠标键_或吊栏已可见时不触发() {
    let mut f = Fixture::new(TriggerCorner::TopLeft);
    let mut blocked = PointerSample {
        pointer: at(5.0, 895.0),
        screens: screens(),
        shelf_frame: None,
        mouse_down: false,
        trigger_blocked: true,
        dismissal_paused: false,
    };
    assert_eq!(f.assistant.sample_pointer(&blocked), ShelfSignal::None);

    // 被阻止期间进入过，之后解除阻止也不算“进入”；先离开再进入。
    blocked.pointer = at(700.0, 450.0);
    blocked.trigger_blocked = false;
    f.assistant.sample_pointer(&blocked);
    blocked.pointer = at(5.0, 895.0);
    blocked.mouse_down = true;
    assert_eq!(f.assistant.sample_pointer(&blocked), ShelfSignal::None);

    blocked.pointer = at(700.0, 450.0);
    blocked.mouse_down = false;
    f.assistant.sample_pointer(&blocked);
    assert_eq!(f.sample(at(5.0, 895.0), true), ShelfSignal::None);
}

// —— 自动收起时钟 ——

/// 让吊栏处于可见、指针在吊栏内的起点。
fn shown(corner: TriggerCorner) -> Fixture {
    let mut f = Fixture::new(corner);
    let inside = at(f.shelf.x + 50.0, f.shelf.y + 40.0);
    assert_eq!(f.sample(inside, true), ShelfSignal::None);
    f
}

fn outside() -> Point {
    at(700.0, 300.0)
}

#[test]
fn 悬停在吊栏内一直保持() {
    let mut f = shown(TriggerCorner::TopLeft);
    let inside = at(f.shelf.x + 50.0, f.shelf.y + 40.0);
    for _ in 0..100 {
        f.advance(1.0);
        assert_eq!(f.sample(inside, true), ShelfSignal::None);
    }
}

#[test]
fn 离开后_2点9秒不收_3秒收() {
    let mut f = shown(TriggerCorner::TopLeft);
    assert_eq!(f.sample(outside(), true), ShelfSignal::None);
    f.advance(2.9);
    assert_eq!(f.sample(outside(), true), ShelfSignal::None);
    f.advance(0.1);
    assert_eq!(f.sample(outside(), true), ShelfSignal::Hide);
}

#[test]
fn 停在触发角内也算区域内() {
    let mut f = shown(TriggerCorner::TopLeft);
    f.sample(outside(), true);
    f.advance(2.0);
    // 回到触发角：取消倒计时。
    assert_eq!(f.sample(at(5.0, 895.0), true), ShelfSignal::None);
    f.advance(30.0);
    assert_eq!(f.sample(at(5.0, 895.0), true), ShelfSignal::None);
}

#[test]
fn 重新进入取消倒计时() {
    let mut f = shown(TriggerCorner::TopLeft);
    f.sample(outside(), true);
    f.advance(2.5);
    let inside = at(f.shelf.x + 50.0, f.shelf.y + 40.0);
    assert_eq!(f.sample(inside, true), ShelfSignal::None);
    f.advance(0.1);
    // 再次离开从头计时，不沿用旧倒计时。
    assert_eq!(f.sample(outside(), true), ShelfSignal::None);
    f.advance(2.9);
    assert_eq!(f.sample(outside(), true), ShelfSignal::None);
    f.advance(0.1);
    assert_eq!(f.sample(outside(), true), ShelfSignal::Hide);
}

fn drag_sample(f: &Fixture, pointer: Point, mouse_down: bool) -> PointerSample {
    PointerSample {
        pointer,
        screens: screens(),
        shelf_frame: Some(f.shelf),
        mouse_down,
        trigger_blocked: false,
        dismissal_paused: false,
    }
}

#[test]
fn 拖拽中保持_在外部结束后重新计时3秒() {
    let mut f = shown(TriggerCorner::TopLeft);
    f.assistant.set_dragging(true);
    for _ in 0..20 {
        f.advance(1.0);
        let s = drag_sample(&f, outside(), true);
        assert_eq!(f.assistant.sample_pointer(&s), ShelfSignal::None);
    }
    // 在吊栏外松开鼠标：拖拽结束，从此刻起重新计时。
    let s = drag_sample(&f, outside(), false);
    assert_eq!(f.assistant.sample_pointer(&s), ShelfSignal::None);
    f.advance(2.0);
    assert_eq!(f.assistant.sample_pointer(&s), ShelfSignal::None);
    f.advance(1.0);
    assert_eq!(f.assistant.sample_pointer(&s), ShelfSignal::Hide);
}

#[test]
fn 显式结束拖拽后同样重新计时() {
    let mut f = shown(TriggerCorner::TopLeft);
    f.assistant.set_dragging(true);
    f.advance(10.0);
    let s = drag_sample(&f, outside(), true);
    assert_eq!(f.assistant.sample_pointer(&s), ShelfSignal::None);
    f.assistant.set_dragging(false);
    assert_eq!(f.assistant.sample_pointer(&s), ShelfSignal::None);
    f.advance(2.9);
    assert_eq!(f.assistant.sample_pointer(&s), ShelfSignal::None);
    f.advance(0.1);
    assert_eq!(f.assistant.sample_pointer(&s), ShelfSignal::Hide);
}

#[test]
fn 弹出加号菜单期间不收起_结束后重新计时() {
    let mut f = shown(TriggerCorner::TopLeft);
    f.sample(outside(), true);
    f.advance(2.5);
    let mut s = drag_sample(&f, outside(), false);
    s.dismissal_paused = true;
    f.advance(30.0);
    assert_eq!(f.assistant.sample_pointer(&s), ShelfSignal::None);
    s.dismissal_paused = false;
    assert_eq!(f.assistant.sample_pointer(&s), ShelfSignal::None);
    f.advance(3.0);
    assert_eq!(f.assistant.sample_pointer(&s), ShelfSignal::Hide);
}

#[test]
fn 吊栏收起后倒计时清零() {
    let mut f = shown(TriggerCorner::TopLeft);
    f.sample(outside(), true);
    f.advance(2.5);
    // 吊栏被手动收起，之后重新展开：倒计时重新开始。
    f.sample(outside(), false);
    let inside = at(f.shelf.x + 50.0, f.shelf.y + 40.0);
    f.sample(inside, true);
    f.sample(outside(), true);
    f.advance(2.9);
    assert_eq!(f.sample(outside(), true), ShelfSignal::None);
}
