//! e2e 场景·吊栏卡片（任务单 02）：近期文件与折叠、卡片内容、空态、吊栏尺寸与四角位置、定期刷新。
//! 断言读取真实 AppKit 视图（卡片视图的文字、frame、滚动位置、窗口 frame），不读核心内部状态。

use std::time::{Duration, SystemTime};

use agentassistant_core::shelf_policy::{Point, Rect, ShelfStripLayout, TriggerCorner};

use super::{ensure, E2e, E2eResult};
use crate::app::actions;
use crate::shelf::visible_frame;

/// 1×1 透明 PNG（能被 NSImage 解码）。
const TINY_PNG: [u8; 70] = [
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0xDA, 0x63, 0x64, 0x60, 0xF8, 0x5F,
    0x0F, 0x00, 0x02, 0x87, 0x01, 0x80, 0xEB, 0x47, 0xBA, 0x92, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

pub fn run(e: &mut E2e) -> E2eResult {
    empty_shelf(e)?;
    recent_window_and_folding(e)?;
    card_contents(e)?;
    shelf_geometry_at_four_corners(e)?;
    periodic_refresh(e)?;
    Ok(())
}

/// 浮点近似相等（0.5 点以内）。
fn is_close(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.5
}

/// 展开吊栏并等它可见。
fn open_shelf(e: &E2e) -> E2eResult {
    e.app(actions::show_shelf);
    ensure!(
        e.wait_until(1.0, |app| app.shelf.is_visible()),
        "展开后吊栏应可见"
    );
    Ok(())
}

fn close_shelf(e: &E2e) -> E2eResult {
    e.app(actions::hide_shelf);
    ensure!(
        e.wait_until(1.0, |app| !app.shelf.is_visible()),
        "收起后吊栏应不可见"
    );
    Ok(())
}

/// 写入文件并把访问时间记为“现在 + 偏移秒”（负为过去）。
fn seed(e: &E2e, name: &str, contents: &[u8], offset_secs: i64) -> E2eResult {
    let path = e.root().files_dir().join(name);
    std::fs::write(&path, contents).map_err(|err| format!("写入 {name} 失败：{err}"))?;
    let now = SystemTime::now();
    let at = if offset_secs >= 0 {
        now + Duration::from_secs(offset_secs as u64)
    } else {
        now - Duration::from_secs(offset_secs.unsigned_abs())
    };
    e.app(|app| app.assistant.record_access_at(name, at))
        .map_err(|err| format!("记录访问失败：{err}"))
}

fn empty_shelf(e: &E2e) -> E2eResult {
    e.clear_files()?;
    open_shelf(e)?;
    let (text, hidden) = e.app(|app| app.shelf.empty_label());
    ensure!(!hidden, "空吊栏应显示空态文案");
    ensure!(
        text == "拖入文件，或按 ⌘V 粘贴",
        "空态文案不符，实际 {text:?}"
    );
    ensure!(
        e.app(|app| app.shelf.card_titles()).is_empty(),
        "空吊栏不应有卡片"
    );
    close_shelf(e)
}

fn recent_window_and_folding(e: &E2e) -> E2eResult {
    e.clear_files()?;
    for i in 0..10 {
        seed(
            e,
            &format!("卡片-{i}.md"),
            format!("# {i}").as_bytes(),
            i - 10,
        )?;
    }
    seed(e, "过期.md", b"old", -3 * 24 * 3600 - 60)?;
    open_shelf(e)?;

    let titles = e.app(|app| app.shelf.card_titles());
    let expected: Vec<String> = (0..10).map(|i| format!("卡片-{i}.md")).collect();
    ensure!(
        titles == expected,
        "应为 10 张近期卡片、旧在左新在右，实际 {titles:?}"
    );
    ensure!(
        !titles.iter().any(|t| t == "过期.md"),
        "过期文件不应出现在吊栏"
    );

    let visible = e.app(|app| app.shelf.visible_card_titles());
    let expected_visible: Vec<String> = (3..10).map(|i| format!("卡片-{i}.md")).collect();
    ensure!(
        visible == expected_visible,
        "应可见最新 7 张（卡片-3..9），实际 {visible:?}"
    );
    ensure!(
        e.app(|app| app.shelf.folded_counts()) == (3, 0),
        "折叠应为 (3,0)，实际 {:?}",
        e.app(|app| app.shelf.folded_counts())
    );
    let ((older, older_hidden), (_, newer_hidden)) = e.app(|app| app.shelf.fold_labels());
    ensure!(
        !older_hidden && older == "‹ 更早 3",
        "左侧折叠文案应为“‹ 更早 3”且可见，实际 {older:?} 隐藏={older_hidden}"
    );
    ensure!(newer_hidden, "右侧没有折叠时“更新 N ›”应隐藏");

    // 鼠标停在左边缘：逐步向更早的文件滚动，最终 (0,3)；停在右边缘则回到最新端。
    let strip = e.app(|app| app.shelf.strip_screen_rect());
    let left = Point {
        x: strip.min_x() + 10.0,
        y: strip.min_y() + strip.height / 2.0,
    };
    let right = Point {
        x: strip.max_x() - 10.0,
        y: strip.min_y() + strip.height / 2.0,
    };
    let before = e.app(|app| app.shelf.scroll_offset());
    e.app(|app| app.shelf.auto_scroll_toward(left));
    let after = e.app(|app| app.shelf.scroll_offset());
    ensure!(
        is_close(before - after, ShelfStripLayout::SCROLL_STEP),
        "左边缘应向更早滚一步（34 点），{before} → {after}"
    );
    for _ in 0..20 {
        e.app(|app| app.shelf.auto_scroll_toward(left));
    }
    ensure!(
        e.app(|app| app.shelf.folded_counts()) == (0, 3),
        "滚到最左后折叠应为 (0,3)，实际 {:?}",
        e.app(|app| app.shelf.folded_counts())
    );
    let ((_, older_hidden), (newer, newer_hidden)) = e.app(|app| app.shelf.fold_labels());
    ensure!(
        older_hidden && !newer_hidden && newer == "更新 3 ›",
        "滚到最左后应只显示“更新 3 ›”，实际 {newer:?}"
    );
    let outside = Point {
        x: strip.min_x() + 10.0,
        y: strip.max_y() + 50.0,
    };
    let steady = e.app(|app| app.shelf.scroll_offset());
    e.app(|app| app.shelf.auto_scroll_toward(outside));
    ensure!(
        e.app(|app| app.shelf.scroll_offset()) == steady,
        "指针不在卡片条垂直范围内时不应滚动"
    );
    for _ in 0..20 {
        e.app(|app| app.shelf.auto_scroll_toward(right));
    }
    ensure!(
        e.app(|app| app.shelf.folded_counts()) == (3, 0),
        "停在右边缘应回到最新端 (3,0)"
    );
    close_shelf(e)
}

fn card_contents(e: &E2e) -> E2eResult {
    e.clear_files()?;
    seed(e, "长文.txt", "x".repeat(3000).as_bytes(), -30)?;
    seed(e, "图.png", &TINY_PNG, -20)?;
    seed(e, "剪贴板历史.md", "暂无记录。".as_bytes(), -10)?;
    open_shelf(e)?;

    let cards = e.app(|app| {
        app.shelf
            .cards()
            .iter()
            .map(|c| {
                (
                    c.title(),
                    c.time_text(),
                    c.excerpt_text(),
                    c.has_thumbnail(),
                    c.border_is_orange(),
                    c.has_badge(),
                    c.tooltip(),
                )
            })
            .collect::<Vec<_>>()
    });
    ensure!(cards.len() == 3, "应有 3 张卡片，实际 {}", cards.len());
    for card in &cards {
        ensure!(!card.1.is_empty(), "卡片 {} 应显示访问时间", card.0);
    }

    let (text, image, clip) = (&cards[0], &cards[1], &cards[2]);
    ensure!(text.0 == "长文.txt", "第 1 张应是长文.txt，实际 {}", text.0);
    ensure!(
        text.2.as_ref().map(String::len) == Some(1800),
        "文本卡片摘录应为前 1800 字节，实际 {:?}",
        text.2.as_ref().map(String::len)
    );
    ensure!(text.3.is_none(), "文本卡片不应有缩略图视图");
    ensure!(!text.4 && !text.5, "普通文本卡片不应有橙色边框与角标");

    ensure!(image.0 == "图.png", "第 2 张应是图.png，实际 {}", image.0);
    ensure!(image.3 == Some(true), "图片卡片应载入缩略图");
    ensure!(image.2.is_none(), "图片卡片不应有文本摘录");

    ensure!(
        clip.0 == "剪贴板历史.md",
        "第 3 张应是剪贴板历史，实际 {}",
        clip.0
    );
    ensure!(clip.4, "剪贴板历史卡片应为橙色边框");
    ensure!(clip.5, "剪贴板历史卡片应带角标");
    ensure!(
        clip.6.contains("剪贴板历史，自动记录复制的文字"),
        "剪贴板历史卡片提示不符：{:?}",
        clip.6
    );
    close_shelf(e)
}

/// 独立于核心实现的期望：吊栏位置 = 可见区 x+10、宽−20、高 84；上缘 y = maxY−88，下缘 y = minY+4。
fn expected_frame(visible: Rect, top: bool) -> Rect {
    Rect {
        x: visible.min_x() + 10.0,
        y: if top {
            visible.max_y() - 88.0
        } else {
            visible.min_y() + 4.0
        },
        width: visible.width - 20.0,
        height: 84.0,
    }
}

fn shelf_geometry_at_four_corners(e: &E2e) -> E2eResult {
    let visible = e.app(|app| visible_frame(app.mtm));
    for corner in TriggerCorner::ALL {
        e.app(|app| app.assistant.set_trigger_corner(corner));
        open_shelf(e)?;
        let frame = e.app(|app| app.shelf.panel_frame());
        let want = expected_frame(visible, corner.is_top());
        ensure!(
            frame == want,
            "{} 的吊栏位置应为 {want:?}，实际 {frame:?}",
            corner.title()
        );
        ensure!(frame.height == 84.0, "吊栏高度应为 84");
        close_shelf(e)?;
    }
    e.app(|app| app.assistant.set_trigger_corner(TriggerCorner::TopLeft));
    Ok(())
}

fn periodic_refresh(e: &E2e) -> E2eResult {
    e.clear_files()?;
    seed(e, "一.md", b"1", -5)?;
    open_shelf(e)?;
    ensure!(
        e.app(|app| app.shelf.card_titles()).len() == 1,
        "应先有 1 张卡片"
    );

    // 外部新增文件：吊栏可见时满 2 秒刷新出现新卡片。时钟冻结后只随推进前进，事件泵钩子直接调用。
    // 展开时刻已在冻结前，先刷新一次让计时从冻结时刻起算。
    e.freeze_clock();
    e.advance_clock(2.0);
    e.app(crate::shelf::tick);
    seed(e, "二.md", b"2", 0)?;
    e.advance_clock(1.9);
    e.app(crate::shelf::tick);
    ensure!(
        e.app(|app| app.shelf.card_titles()).len() == 1,
        "不足 2 秒不应刷新"
    );
    e.advance_clock(0.1);
    e.app(crate::shelf::tick);
    ensure!(
        e.app(|app| app.shelf.card_titles()).len() == 2,
        "吊栏可见时应每 2 秒刷新并出现新卡片"
    );
    ensure!(
        e.app(|app| app.shelf.card_titles()) == ["一.md", "二.md"],
        "新卡片应在最新一端"
    );

    // 内容不变：再过两个刷新周期也不应重建。
    let rebuilds = e.app(|app| app.shelf.rebuild_count());
    for _ in 0..2 {
        e.advance_clock(2.0);
        e.app(crate::shelf::tick);
    }
    e.spin(0.2);
    ensure!(
        e.app(|app| app.shelf.rebuild_count()) == rebuilds,
        "内容不变时不应重建卡片"
    );
    e.resume_clock();
    close_shelf(e)
}
