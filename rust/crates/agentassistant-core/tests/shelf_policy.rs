//! 吊栏策略的纯几何规则：卡片条布局（ShelfStripLayout）、触发角几何、吊栏位置、边缘自动滚动。
//! 对应原版 `--self-test` 的 ShelfStripLayout 与四角几何断言（含负坐标多屏）。

use agentassistant_core::shelf_policy::{Point, Rect, ShelfStripLayout as L, TriggerCorner};

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

fn pt(x: f64, y: f64) -> Point {
    Point { x, y }
}

#[test]
fn visible_count_follows_the_original_strip_rules() {
    assert_eq!(L::visible_count(0, 2000.0), 0, "空吊栏不显示卡片");
    assert_eq!(L::visible_count(5, 2000.0), 5, "少量文件全显");
    assert_eq!(L::visible_count(12, 2000.0), 7, "最多同时显示 7 张");
    assert_eq!(L::visible_count(12, L::width(4)), 4, "窄屏显示更少");
    assert_eq!(L::visible_count(12, 10.0), 1, "至少 1 张");
    assert_eq!(L::visible_count(12, -50.0), 1, "负宽度也至少 1 张");
}

#[test]
fn strip_metrics_match_the_original_constants() {
    assert_eq!(L::PITCH, 136.0);
    assert_eq!(L::width(1), 112.0 + 16.0);
    assert_eq!(L::width(7), 7.0 * 136.0 - 24.0 + 16.0);
    assert_eq!(L::width(0), 0.0);
    assert_eq!(L::card_x(0), 8.0);
    assert_eq!(L::card_x(3), 8.0 + 3.0 * 136.0);
}

#[test]
fn newest_offset_keeps_the_newest_end_visible() {
    assert_eq!(L::newest_offset(12, L::width(7)), L::card_x(5) - L::INSET);
    assert_eq!(L::newest_offset(3, L::width(3)), 0.0, "全部放得下时不偏移");
    assert_eq!(L::newest_offset(0, 500.0), 0.0);
}

#[test]
fn available_width_reserves_the_fold_gutters_and_the_add_button() {
    // 画布宽 − 2×76 − 12 − 28
    assert_eq!(L::available_width(1420.0), 1420.0 - 152.0 - 40.0);
}

#[test]
fn selected_corner_triggers_and_other_corners_and_menu_bar_middle_do_not() {
    let frames = [
        rect(0.0, 0.0, 1440.0, 900.0),
        rect(-1920.0, -400.0, 1920.0, 1080.0),
    ];
    for frame in frames {
        let corners = [
            (
                TriggerCorner::TopLeft,
                pt(frame.min_x() + 1.0, frame.max_y() - 1.0),
            ),
            (
                TriggerCorner::TopRight,
                pt(frame.max_x() - 1.0, frame.max_y() - 1.0),
            ),
            (
                TriggerCorner::BottomLeft,
                pt(frame.min_x() + 1.0, frame.min_y() + 1.0),
            ),
            (
                TriggerCorner::BottomRight,
                pt(frame.max_x() - 1.0, frame.min_y() + 1.0),
            ),
        ];
        for (corner, point) in corners {
            assert!(
                corner.contains(point, frame),
                "{corner:?} 应在 {point:?} 触发"
            );
            assert!(
                !corner.contains(pt(frame.x + frame.width / 2.0, frame.max_y() - 1.0), frame),
                "菜单栏中部不触发"
            );
            for (other, other_point) in corners {
                if other != corner {
                    assert!(
                        !corner.contains(other_point, frame),
                        "{corner:?} 不应被 {other:?} 的角触发"
                    );
                }
            }
            assert!(
                frame.contains_rect(&corner.shelf_frame(frame)),
                "吊栏应在所选屏幕内"
            );
        }
    }
}

#[test]
fn trigger_area_is_exactly_32_by_32() {
    let frame = rect(0.0, 0.0, 1440.0, 900.0);
    let c = TriggerCorner::TopLeft;
    assert!(c.contains(pt(31.9, 868.1), frame));
    assert!(!c.contains(pt(32.0, 890.0), frame), "右边界不含");
    assert!(!c.contains(pt(10.0, 867.9), frame), "下边界之外");
    let br = TriggerCorner::BottomRight;
    assert!(br.contains(pt(1408.0, 0.0), frame));
    assert!(!br.contains(pt(1407.9, 10.0), frame));
}

#[test]
fn shelf_frame_is_screen_width_minus_20_by_84_at_the_selected_edge() {
    let visible = rect(0.0, 25.0, 1440.0, 850.0);
    for (corner, expected_y) in [
        (TriggerCorner::TopLeft, 25.0 + 850.0 - 88.0),
        (TriggerCorner::TopRight, 25.0 + 850.0 - 88.0),
        (TriggerCorner::BottomLeft, 25.0 + 4.0),
        (TriggerCorner::BottomRight, 25.0 + 4.0),
    ] {
        let f = corner.shelf_frame(visible);
        assert_eq!(
            (f.x, f.y, f.width, f.height),
            (10.0, expected_y, 1420.0, 84.0),
            "{corner:?}"
        );
    }
}

#[test]
fn default_corner_is_top_left_and_titles_are_chinese() {
    assert_eq!(TriggerCorner::default(), TriggerCorner::TopLeft);
    let titles: Vec<_> = TriggerCorner::ALL.iter().map(|c| c.title()).collect();
    assert_eq!(titles, ["左上角", "右上角", "左下角", "右下角"]);
}

#[test]
fn auto_scroll_moves_toward_the_pointer_side_in_steps_and_clamps() {
    let strip = rect(300.0, 500.0, 944.0, 76.0);
    let max = 408.0;
    // 左端触发带（含左侧预留区）向更早滚
    assert_eq!(
        L::auto_scroll_target(pt(310.0, 520.0), strip, 408.0, max),
        374.0
    );
    assert_eq!(
        L::auto_scroll_target(pt(300.0 - 76.0, 520.0), strip, 408.0, max),
        374.0
    );
    assert_eq!(
        L::auto_scroll_target(pt(330.0, 520.0), strip, 10.0, max),
        0.0,
        "不越过最左"
    );
    // 右端触发带向更新滚
    assert_eq!(
        L::auto_scroll_target(pt(1240.0, 520.0), strip, 100.0, max),
        134.0
    );
    assert_eq!(
        L::auto_scroll_target(pt(1244.0 + 76.0, 520.0), strip, 400.0, max),
        408.0,
        "不越过最右"
    );
    // 中间、垂直范围之外、预留区之外不动
    assert_eq!(
        L::auto_scroll_target(pt(700.0, 520.0), strip, 100.0, max),
        100.0
    );
    assert_eq!(
        L::auto_scroll_target(pt(310.0, 499.0), strip, 100.0, max),
        100.0
    );
    assert_eq!(
        L::auto_scroll_target(pt(310.0, 577.0), strip, 100.0, max),
        100.0
    );
    assert_eq!(
        L::auto_scroll_target(pt(300.0 - 77.0, 520.0), strip, 100.0, max),
        100.0
    );
}

#[test]
fn visible_range_excludes_cards_folded_at_either_side() {
    // 9 张卡、可视宽度 7 张（条宽 = width(7)）：贴右（最新端）时显示第 2..9 张，更早的 2 张折叠。
    let viewport = L::width(7);
    let offset = L::newest_offset(9, viewport);
    assert_eq!(L::visible_range(9, viewport, offset), 2..9);
    // 滚到最左：显示第 0..7 张，更新的 2 张折叠。
    assert_eq!(L::visible_range(9, viewport, 0.0), 0..7);
    // 总数不超过可视数时全部可见；没有卡片为空。
    let all = L::width(3);
    assert_eq!(L::visible_range(3, all, 0.0), 0..3);
    assert_eq!(L::visible_range(0, all, 0.0), 0..0);
}

#[test]
fn visible_range_uses_the_card_midpoint_for_partially_scrolled_cards() {
    let viewport = L::width(3);
    // 卡片 i 的中点 = card_x(i) + 56；滚动 80 点：卡 0 中点 64 ≥ 80 否 → 折叠；卡 1 中点 200 在内。
    let range = L::visible_range(9, viewport, 80.0);
    assert_eq!(range.start, 1);
    assert!(range.end - range.start <= 3);
}
