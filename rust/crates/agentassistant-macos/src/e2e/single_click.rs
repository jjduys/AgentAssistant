//! e2e 场景·单击吊栏卡片即打开（任务单 11，用户故事 75）。
//!
//! 与用户使用时相同的条件：吊栏经触发角真实展开（非激活面板、触发与收起采样照常运行），指针停在卡片上，
//! 向卡片投递一次合成的真实鼠标单击——在本进程内构造 `NSEvent`（按下、抬起各一个，windowNumber 为吊栏面板），
//! 放进本应用事件队列，由事件循环取出后经 `NSApplication sendEvent:` 分发；不直接调用卡片的处理函数，
//! 也不做任何系统级事件注入。断言一次单击即在编辑标签组中打开对应文档并选中它的标签。
//!
//! 覆盖三种单击：
//! 1. 本应用不在前台、吊栏是 key 窗口，单击文字卡片的摘录；
//! 2. 本应用在前台、另一个编辑窗口是 key 窗口（吊栏不是 key），单击图片卡片的缩略图；
//! 3. 同 2，单击文字卡片底部的文件名标签（已打开的文档切到它的标签）。
//!
//! 环境降级（按条目）：无法让编辑窗口取得 key（第 2、3 种的前提，屏幕锁定时即如此）时，经 `E2e::unverified`
//! 以固定前缀行报告“未验证”并只跳过对应单击；第 1 种不依赖 key，锁屏时照常执行并断言。
//! 未验证项不算通过：验收脚本默认因此判不通过（见 `VALIDATION.md`）。

use agentassistant_core::shelf_policy::{Point, TriggerCorner};
use objc2::rc::Retained;
use objc2_app_kit::{
    NSApplication, NSEvent, NSEventModifierFlags, NSEventType, NSScreen, NSView, NSWindow,
};
use objc2_foundation::{NSPoint, NSProcessInfo};

use super::open_edit::settle_inactive;
use super::{ensure, E2e, E2eResult};
use crate::app::actions;
use crate::dialogs;
use crate::trigger;

/// 1×1 透明 PNG（能被 NSImage 解码）。
const TINY_PNG: [u8; 70] = [
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0xDA, 0x63, 0x64, 0x60, 0xF8, 0x5F,
    0x0F, 0x00, 0x02, 0x87, 0x01, 0x80, 0xEB, 0x47, 0xBA, 0x92, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

const TEXT_CARD: &str = "单击打开.md";
const IMAGE_CARD: &str = "单击打开.png";

pub fn run(e: &mut E2e) -> E2eResult {
    // 锁屏时不整体跳过（任务单 15）：合成点击在本进程内投递，锁屏下同样到达卡片；
    // 只有确实依赖编辑窗口取得 key 的第 2、3 种单击按条目降级（见 `single_click_opens`）。
    let result = scenarios(e);
    cleanup(e);
    result
}

fn scenarios(e: &mut E2e) -> E2eResult {
    e.clear_files()?;
    e.seed_file(TEXT_CARD, "# 标题\n\n第一行正文\n第二行正文\n第三行正文")?;
    std::fs::write(e.root().files_dir().join(IMAGE_CARD), TINY_PNG)
        .map_err(|err| format!("写入图片失败：{err}"))?;
    e.freeze_clock();
    settle_inactive(e);
    single_click_opens(e, TEXT_CARD, Spot::Body, Focus::Shelf)?;
    single_click_opens(e, IMAGE_CARD, Spot::Body, Focus::Editor(TEXT_CARD))?;
    single_click_opens(e, TEXT_CARD, Spot::NameLabel, Focus::Editor(IMAGE_CARD))?;
    e.resume_clock();
    Ok(())
}

/// 单击落在卡片上的位置。
#[derive(Debug, Clone, Copy)]
enum Spot {
    /// 卡片中部：文字卡片的摘录、图片卡片的缩略图。
    Body,
    /// 底部文件名标签。
    NameLabel,
}

/// 单击前的 key 窗口。
#[derive(Debug, Clone, Copy)]
enum Focus {
    /// 吊栏展开后自己成为 key 窗口（`present` 里 `makeKeyWindow`）。
    Shelf,
    /// 吊栏展开后，给定文档的编辑窗口取得 key（用户刚在编辑窗口里，或关闭窗口后 AppKit 把 key 交给别的窗口）。
    Editor(&'static str),
}

/// 经触发角真实展开吊栏，按 `focus` 布置 key 窗口，对 `name` 的卡片在 `spot` 处单击一次，
/// 断言该文档在编辑标签组中打开且是选中的标签。
fn single_click_opens(e: &E2e, name: &str, spot: Spot, focus: Focus) -> E2eResult {
    expand_shelf(e)?;

    let (panel, view) = e
        .app(|app| {
            let card = app.shelf.cards().iter().find(|c| c.title() == name)?;
            let view: Retained<NSView> = card.view().into();
            let window = view.window()?;
            Some((window, view))
        })
        .ok_or(format!("吊栏上应有 {name} 的卡片"))?;
    // 单击位置：卡片坐标 → 窗口坐标 → 屏幕坐标。
    let bounds = view.bounds();
    let local = match spot {
        Spot::Body => NSPoint::new(bounds.size.width / 2.0, bounds.size.height / 2.0 + 6.0),
        Spot::NameLabel => NSPoint::new(20.0, 7.0),
    };
    let in_window = view.convertPoint_toView(local, None);
    let on_screen = panel.convertPointToScreen(in_window);
    // 指针停在卡片上（与真人一样），触发与收起采样继续运行。
    park(
        e,
        Point {
            x: on_screen.x,
            y: on_screen.y,
        },
        false,
    );

    if let Focus::Editor(other) = focus {
        let window = e
            .app(|app| app.editors.window(other))
            .ok_or(format!("{other} 的编辑窗口应仍然打开"))?;
        window.makeKeyWindow();
        if !e.wait_until(1.0, |_| window.isKeyWindow() && !panel.isKeyWindow()) {
            e.unverified(
                &format!("单击 {name}（{spot:?}，{focus:?}）"),
                "编辑窗口无法取得 key",
            );
            return Ok(());
        }
    }

    let hit = panel
        .contentView()
        // 内容视图铺满窗口、原点为 0：其父视图坐标即窗口坐标。
        .and_then(|content| content.hitTest(in_window))
        .map(|v| v.class().name().to_string_lossy().into_owned())
        .unwrap_or_else(|| "<无>".into());
    let shelf_key = panel.isKeyWindow();
    println!("e2e: 单击 {name}（{spot:?}，{focus:?}）：命中视图 {hit}，吊栏 key={shelf_key}");

    click_once(e, &panel, in_window);
    ensure!(
        e.wait_until(1.5, |app| app.editors.has_window(name)),
        "单击一次吊栏上的 {name} 卡片（{spot:?}，{focus:?}）应打开该文档（命中视图 {hit}，单击前吊栏 key={shelf_key}，吊栏可见={}）",
        e.app(|app| app.shelf.is_visible())
    );
    let window = e.app(|app| app.editors.window(name)).unwrap();
    let selected = || {
        window
            .tabGroup()
            .and_then(|g| g.selectedWindow())
            .is_some_and(|s| std::ptr::eq(&*s, &*window))
    };
    ensure!(
        e.wait_until(1.5, |_| selected()),
        "{name} 应是编辑标签组中选中的标签（标签数 {}）",
        window.tabbedWindows().map_or(1, |w| w.len())
    );
    Ok(())
}

/// 经触发角真实展开吊栏并等布局稳定（与真人移到触发角、再移到卡片上所需的时间相当）。
pub(super) fn expand_shelf(e: &E2e) -> E2eResult {
    let (center, corner) = e.app(|app| {
        let f = NSScreen::mainScreen(app.mtm).map(|s| s.frame()).unwrap();
        (
            Point {
                x: f.origin.x + f.size.width / 2.0,
                y: f.origin.y + f.size.height / 2.0,
            },
            Point {
                x: f.origin.x + 5.0,
                y: f.origin.y + f.size.height - 5.0,
            },
        )
    });
    e.app(|app| app.assistant.set_trigger_corner(TriggerCorner::TopLeft));
    e.app(|app| app.shelf.hide());
    park(e, center, false);
    park(e, corner, false);
    ensure!(
        e.app(|app| app.shelf.is_visible()),
        "进入触发角后吊栏应展开"
    );
    // 让展开后的布局、key 状态与跟踪区稳定下来（与真人移到卡片上所需的时间相当）。
    e.spin(0.3);
    Ok(())
}

/// 投递一次单击：按下与抬起两个合成 NSEvent 依次放进本应用事件队列，
/// 由 [`E2e::spin`] 取出并经 `NSApplication sendEvent:` 分发（视图在 mouseDown 里若进入跟踪循环，
/// 会自己从队列取到抬起事件，与真实点击一致）。
pub(super) fn click_once(e: &E2e, window: &NSWindow, in_window: NSPoint) {
    let nsapp = NSApplication::sharedApplication(objc2::MainThreadMarker::new().unwrap());
    let now = NSProcessInfo::processInfo().systemUptime();
    let number = window.windowNumber();
    let make = |kind: NSEventType, at: f64| {
        NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind,
            in_window,
            NSEventModifierFlags::empty(),
            at,
            number,
            None,
            0,
            1,
            if kind == NSEventType::LeftMouseDown { 1.0 } else { 0.0 },
        )
        .expect("构造鼠标事件")
    };
    let down = make(NSEventType::LeftMouseDown, now);
    let up = make(NSEventType::LeftMouseUp, now + 0.08);
    nsapp.postEvent_atStart(&down, false);
    nsapp.postEvent_atStart(&up, false);
    e.spin(0.2);
}

/// 注入指针状态并立即采样一次（与事件泵定时器调用同一个钩子）。
fn park(e: &E2e, point: Point, mouse_down: bool) {
    e.app(|app| {
        app.trigger.inject_pointer(Some((point, mouse_down)));
        trigger::tick(app);
    });
}

fn close_window(e: &E2e, name: &str) -> E2eResult {
    if let Some(window) = e.app(|app| app.editors.window(name)) {
        window.performClose(None);
        ensure!(
            e.wait_until(2.0, |app| !app.editors.has_window(name)),
            "关闭 {name} 的窗口后应从表中移除"
        );
    }
    Ok(())
}

fn cleanup(e: &E2e) {
    for name in [TEXT_CARD, IMAGE_CARD] {
        let _ = close_window(e, name);
    }
    e.app(actions::hide_shelf);
    e.resume_clock();
    let _ = e.clear_files();
    settle_inactive(e);
}

// ───────────── 任务单 14：单击卡片打开吊栏当前显示的全部文件（用户故事 81–84）─────────────

/// 本场景用到的全部文件名（清理用）。
const VISIBLE_FILES: [&str; 11] = [
    "f1.md", "f2.md", "f3.md", "f4.md", "f5.md", "f6.md", "f7.md", "f8.md", "f9.md", "f10.md",
    "bad.txt",
];

/// 场景入口：单击一张卡片，吊栏当前可见的全部卡片按卡片顺序作为标签打开，点中的被选中，
/// 只有点中的记访问；失败隔离；“＋”仍只开单个（⌃⌥Return 见 `latest_all.rs`）。
/// 点击与单击场景相同：本进程内合成按下、抬起事件，经 `NSApplication sendEvent:` 分发。
/// 屏幕锁定时只有“点中文件成为 key”一项降级为未验证，其余断言照常执行。
pub fn run_visible(e: &mut E2e) -> E2eResult {
    let result = visible_scenarios(e);
    close_all(e);
    e.app(actions::hide_shelf);
    e.resume_clock();
    let _ = e.clear_files();
    settle_inactive(e);
    result
}

fn visible_scenarios(e: &mut E2e) -> E2eResult {
    let locked = e.screen_locked();
    let all = |extra: &[&str]| -> Vec<String> { extra.iter().map(|s| s.to_string()).collect() };
    let nine = all(&[
        "f1.md", "f2.md", "f3.md", "f4.md", "f5.md", "f6.md", "f7.md", "f8.md", "f9.md",
    ]);

    // ① 冷启动（没有已开窗口）：单击中间一张。
    prepare(e, &nine)?;
    expand_shelf(e)?;
    let visible = e.app(|app| app.shelf.visible_card_titles());
    ensure!(
        visible.len() >= 3 && visible.len() < nine.len(),
        "测试前提：吊栏应有折叠卡片且可见 ≥3 张，实际可见 {visible:?}"
    );
    ensure!(
        !visible.contains(&"f1.md".to_string()),
        "最旧的卡片应折叠在左侧，实际可见 {visible:?}"
    );
    let target = visible[visible.len() / 2].clone();
    let before = access_stamps(e);
    click_card(e, &target)?;
    ensure!(
        e.wait_until(2.0, |app| app.editors.window_count() >= visible.len()),
        "单击 {target} 后应打开全部可见卡片 {visible:?}，实际窗口数 {}",
        e.app(|app| app.editors.window_count())
    );
    // 随之打开的首个标签（组里最先建的窗口）必须显示，系统会让它成为 key：
    // 屏幕锁定时 key 通知不会真的发出，这里补发同一条通知（v1.5 起窗口成为 key 不记访问，断言它确实不记）。
    if let Some(first) = e.app(|app| app.editors.window(&visible[0])) {
        post_became_key(&first);
    }
    e.spin(0.5);
    ensure!(
        tab_names(e, &nine) == visible,
        "标签组成员与顺序应等于可见卡片 {visible:?}，实际 {:?}",
        tab_names(e, &nine)
    );
    ensure!(
        selected_name(e, &nine).as_deref() == Some(target.as_str()),
        "选中的标签应是点中的 {target}，实际 {:?}",
        selected_name(e, &nine)
    );
    ensure!(
        !e.app(|app| app.editors.has_window("f1.md")),
        "折叠的卡片 f1.md 不应被打开"
    );
    let after = access_stamps(e);
    ensure!(
        changed(&before, &after) == vec![target.clone()],
        "只有点中的 {target} 应记访问，实际变化 {:?}",
        changed(&before, &after)
    );
    if locked {
        e.unverified(
            "批量打开：点中文件成为 key 窗口",
            "屏幕已锁定，窗口无法成为 key",
        );
    } else {
        let window = e.app(|app| app.editors.window(&target)).unwrap();
        ensure!(window.isKeyWindow(), "点中的 {target} 应成为 key 窗口");
    }

    // 任务单 15：只有点中文件记访问是基于状态的——卡顿、后台时系统把随之打开的标签置为 key 也不记；
    // 用户明确点它的标签才记。
    only_user_selection_records_access(e, &visible, &target, &nine)?;

    // ② 已有一个文件开着：不重复、保持原位。
    close_all(e);
    prepare(e, &nine)?;
    expand_shelf(e)?;
    let first_visible = e.app(|app| app.shelf.visible_card_titles());
    let pre = first_visible[1].clone();
    e.app(|app| crate::editor::open_file(app, &pre));
    ensure!(
        e.wait_until(1.5, |app| app.editors.has_window(&pre)),
        "预先打开 {pre} 失败"
    );
    e.advance_clock(1.0);
    e.app(crate::editor::refresh_shelf);
    expand_shelf(e)?;
    let visible = e.app(|app| app.shelf.visible_card_titles());
    ensure!(visible.contains(&pre), "{pre} 应仍可见，实际 {visible:?}");
    let target = visible
        .iter()
        .find(|n| **n != pre)
        .cloned()
        .ok_or("应有未打开的可见卡片")?;
    let mut expected = vec![pre.clone()];
    expected.extend(visible.iter().filter(|n| **n != pre).cloned());
    let before = access_stamps(e);
    click_card(e, &target)?;
    ensure!(
        e.wait_until(2.0, |app| app.editors.window_count() >= visible.len()),
        "单击 {target} 后窗口数应为 {}，实际 {}",
        visible.len(),
        e.app(|app| app.editors.window_count())
    );
    e.spin(0.5);
    ensure!(
        e.app(|app| app.editors.window_count()) == visible.len(),
        "已开着的 {pre} 不应重复开标签"
    );
    ensure!(
        tab_names(e, &nine) == expected,
        "已开着的 {pre} 应保持第一位，其余按卡片顺序追加，期望 {expected:?}，实际 {:?}",
        tab_names(e, &nine)
    );
    ensure!(
        selected_name(e, &nine).as_deref() == Some(target.as_str()),
        "选中的标签应是点中的 {target}，实际 {:?}",
        selected_name(e, &nine)
    );
    let after = access_stamps(e);
    ensure!(
        changed(&before, &after) == vec![target.clone()],
        "只有点中的 {target} 应记访问（{pre} 已开着也不变），实际变化 {:?}",
        changed(&before, &after)
    );

    // ③ 失败隔离：可见卡片里有一个非 UTF-8 文本。
    close_all(e);
    let mut with_bad = all(&[
        "f1.md", "f2.md", "f3.md", "f4.md", "f5.md", "f6.md", "f7.md",
    ]);
    with_bad.push("bad.txt".into());
    with_bad.push("f8.md".into());
    prepare(e, &with_bad)?;
    expand_shelf(e)?;
    let visible = e.app(|app| app.shelf.visible_card_titles());
    ensure!(
        visible.contains(&"bad.txt".to_string()) && visible.len() >= 3,
        "测试前提：bad.txt 应可见，实际 {visible:?}"
    );
    let good: Vec<String> = visible
        .iter()
        .filter(|n| *n != "bad.txt")
        .cloned()
        .collect();
    let target = good.last().cloned().unwrap();
    let _ = dialogs::take_recorded();
    let before = access_stamps(e);
    click_card(e, &target)?;
    ensure!(
        e.wait_until(2.0, |app| app.editors.window_count() >= good.len()),
        "bad.txt 打开失败不应影响其余：期望 {good:?}，实际窗口数 {}",
        e.app(|app| app.editors.window_count())
    );
    e.spin(0.5);
    ensure!(
        tab_names(e, &with_bad) == good,
        "标签应为 {good:?}，实际 {:?}",
        tab_names(e, &with_bad)
    );
    ensure!(
        selected_name(e, &with_bad).as_deref() == Some(target.as_str()),
        "选中的标签应是点中的 {target}"
    );
    let errors = dialogs::take_recorded();
    ensure!(
        errors.len() == 1 && errors[0].contains("UTF-8"),
        "bad.txt 应有且仅有一条失败提示，实际 {errors:?}"
    );
    let after = access_stamps(e);
    ensure!(
        changed(&before, &after) == vec![target.clone()],
        "失败项不记访问，只有 {target} 变化，实际 {:?}",
        changed(&before, &after)
    );
    // 点中的文件失败：其余仍打开。
    close_all(e);
    expand_shelf(e)?;
    let visible = e.app(|app| app.shelf.visible_card_titles());
    let good: Vec<String> = visible
        .iter()
        .filter(|n| *n != "bad.txt")
        .cloned()
        .collect();
    let _ = dialogs::take_recorded();
    click_card(e, "bad.txt")?;
    ensure!(
        e.wait_until(2.0, |app| app.editors.window_count() >= good.len()),
        "点中的 bad.txt 失败时其余应照常打开：期望 {good:?}，实际窗口数 {}",
        e.app(|app| app.editors.window_count())
    );
    e.spin(0.5);
    ensure!(
        tab_names(e, &with_bad) == good,
        "标签应为 {good:?}，实际 {:?}",
        tab_names(e, &with_bad)
    );
    ensure!(
        dialogs::take_recorded().len() == 1,
        "点中的 bad.txt 失败应有一条提示"
    );
    failed_click_shown_tab_records_nothing(e, &with_bad)?;

    // ⑤ 任务单 15：mouseUp 那一刻快照可见清单。翻到较早的卡片后单击，在事件泵执行打开之前吊栏刷新
    // （新文件加入、卡片条重建并回到最新一端）：打开的仍是单击那一刻看到的那几张。
    close_all(e);
    prepare(e, &nine)?;
    expand_shelf(e)?;
    scroll_to_oldest(e)?;
    let seen = e.app(|app| app.shelf.visible_card_titles());
    ensure!(
        seen.first().map(String::as_str) == Some("f1.md"),
        "测试前提：翻到最旧一端后应能看到 f1.md，实际 {seen:?}"
    );
    let target = seen[seen.len() / 2].clone();
    let (panel, at) = card_point(e, &target)?;
    click_sync(&panel, at);
    shelf_changes(e, "f10.md")?;
    ensure!(
        e.app(|app| app.shelf.visible_card_titles()) != seen,
        "测试前提：刷新后吊栏可见卡片应已变化"
    );
    ensure!(
        e.wait_until(2.0, |app| app.editors.has_window(&target)),
        "单击 {target} 后应打开它"
    );
    e.spin(0.5);
    let mut known = nine.clone();
    known.push("f10.md".into());
    ensure!(
        tab_names(e, &known) == seen,
        "打开集合应是单击那一刻可见的 {seen:?}（不受随后的吊栏刷新影响），实际 {:?}",
        tab_names(e, &known)
    );
    ensure!(
        selected_name(e, &known).as_deref() == Some(target.as_str()),
        "选中的标签应是点中的 {target}，实际 {:?}",
        selected_name(e, &known)
    );

    // ④ 回归：“＋”新建仍只开单个文件（⌃⌥Return 改为打开默认展示的全部，见 `latest_all.rs`）。
    close_all(e);
    prepare(e, &nine)?;
    crate::editor::push_card_action(crate::editor::CardAction::NewTab);
    ensure!(
        e.wait_until(2.0, |app| app.editors.window_count() == 1),
        "“＋”新建只应开 1 个窗口，实际 {}",
        e.app(|app| app.editors.window_count())
    );
    Ok(())
}

/// 清空并重建文件，按给定顺序依次记访问（间隔 1 秒，受控时钟），使卡片顺序左旧右新即给定顺序；
/// 文件 `bad.txt` 写入非法 UTF-8，其余写 Markdown 文本。刷新吊栏数据。
pub(super) fn prepare(e: &E2e, names: &[String]) -> E2eResult {
    e.app(actions::hide_shelf);
    e.clear_files()?;
    e.freeze_clock();
    for name in names {
        if name == "bad.txt" {
            std::fs::write(e.root().files_dir().join(name), [0x80u8, 0x81, 0x82])
                .map_err(|err| format!("写入 {name} 失败：{err}"))?;
        } else {
            e.seed_file(name, &format!("# {name}\n正文"))?;
        }
    }
    for name in names {
        e.app(|app| app.assistant.touch_file(name))
            .map_err(|err| format!("记访问 {name} 失败：{err}"))?;
        e.advance_clock(1.0);
    }
    e.app(crate::editor::refresh_shelf);
    settle_inactive(e);
    Ok(())
}

/// 单击展开中的吊栏上名为 `name` 的卡片中部一次。
fn click_card(e: &E2e, name: &str) -> E2eResult {
    let (panel, view) = e
        .app(|app| {
            let card = app.shelf.cards().iter().find(|c| c.title() == name)?;
            let view: Retained<NSView> = card.view().into();
            Some((view.window()?, view))
        })
        .ok_or(format!("吊栏上应有 {name} 的卡片"))?;
    let bounds = view.bounds();
    let local = NSPoint::new(bounds.size.width / 2.0, bounds.size.height / 2.0 + 6.0);
    let in_window = view.convertPoint_toView(local, None);
    let on_screen = panel.convertPointToScreen(in_window);
    park(
        e,
        Point {
            x: on_screen.x,
            y: on_screen.y,
        },
        false,
    );
    click_once(e, &panel, in_window);
    Ok(())
}

/// 与 `name` 所在编辑标签组的成员（按标签顺序）对应的文件名；没有编辑窗口为空。
pub(super) fn tab_names(e: &E2e, known: &[String]) -> Vec<String> {
    e.app(|app| {
        let Some(any) = known.iter().find_map(|n| app.editors.window(n)) else {
            return Vec::new();
        };
        let members: Vec<Retained<NSWindow>> = match any.tabbedWindows() {
            Some(list) => list.iter().collect(),
            None => vec![any],
        };
        members
            .iter()
            .filter_map(|w| {
                known
                    .iter()
                    .find(|n| {
                        app.editors
                            .window(n)
                            .is_some_and(|x| std::ptr::eq(&*x, &**w))
                    })
                    .cloned()
            })
            .collect()
    })
}

/// 编辑标签组里选中的标签对应的文件名。
pub(super) fn selected_name(e: &E2e, known: &[String]) -> Option<String> {
    e.app(|app| {
        let any = known.iter().find_map(|n| app.editors.window(n))?;
        let selected = any.tabGroup()?.selectedWindow()?;
        known
            .iter()
            .find(|n| {
                app.editors
                    .window(n)
                    .is_some_and(|x| std::ptr::eq(&*x, &*selected))
            })
            .cloned()
    })
}

/// 读 `.access-history.json`：文件名 → 访问时间的原文。
pub(super) fn access_stamps(e: &E2e) -> std::collections::BTreeMap<String, String> {
    let text = std::fs::read_to_string(e.root().files_dir().join(".access-history.json"))
        .unwrap_or_default();
    text.trim()
        .trim_start_matches('{')
        .trim_end_matches('}')
        .split(',')
        .filter_map(|pair| {
            let (name, value) = pair.split_once("\":")?;
            Some((
                name.trim().trim_matches('"').to_string(),
                value.trim().to_string(),
            ))
        })
        .collect()
}

/// 前后两次快照里值有变化（含新增）的文件名，按名称排序。
pub(super) fn changed(
    before: &std::collections::BTreeMap<String, String>,
    after: &std::collections::BTreeMap<String, String>,
) -> Vec<String> {
    after
        .iter()
        .filter(|(k, v)| before.get(*k) != Some(v))
        .map(|(k, _)| k.clone())
        .collect()
}

/// 关闭本场景打开的全部编辑窗口。
pub(super) fn close_all(e: &E2e) {
    let mut names: Vec<&str> = VISIBLE_FILES.to_vec();
    names.push("未命名.md");
    for name in names {
        let _ = close_window(e, name);
    }
    e.spin(0.3);
}

/// 发出系统在窗口成为 key 时会发的通知（与真实成为 key 时窗口代理收到的同一条通知）。
pub(super) fn post_became_key(window: &NSWindow) {
    // SAFETY: 常量字符串由 AppKit 导出。
    let name = unsafe { objc2_app_kit::NSWindowDidBecomeKeyNotification };
    let object: &objc2::runtime::AnyObject = window;
    unsafe {
        objc2_foundation::NSNotificationCenter::defaultCenter()
            .postNotificationName_object(name, Some(object));
    }
}

// ───────────── 任务单 15：批量打开的两项修正（两条打开路径共用的断言）─────────────

/// 吊栏上名为 `name` 的卡片中部：所在窗口（吊栏面板）与窗口坐标。
fn card_point(e: &E2e, name: &str) -> Result<(Retained<NSWindow>, NSPoint), String> {
    let (panel, view) = e
        .app(|app| {
            let card = app.shelf.cards().iter().find(|c| c.title() == name)?;
            let view: Retained<NSView> = card.view().into();
            Some((view.window()?, view))
        })
        .ok_or(format!("吊栏上应有 {name} 的卡片"))?;
    let bounds = view.bounds();
    let local = NSPoint::new(bounds.size.width / 2.0, bounds.size.height / 2.0 + 6.0);
    Ok((panel, view.convertPoint_toView(local, None)))
}

/// 一次单击：本进程内构造按下与抬起两个 NSEvent，立即依次经 `NSApplication sendEvent:` 同步分发
/// （与事件循环分发同一入口，但不经事件队列，所以返回前事件泵不会运行，卡片动作仍在队列里）。
fn click_sync(window: &NSWindow, in_window: NSPoint) {
    let nsapp = NSApplication::sharedApplication(objc2::MainThreadMarker::new().unwrap());
    let now = NSProcessInfo::processInfo().systemUptime();
    for (kind, at, pressure) in [
        (NSEventType::LeftMouseDown, now, 1.0),
        (NSEventType::LeftMouseUp, now + 0.08, 0.0),
    ] {
        let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind,
            in_window,
            NSEventModifierFlags::empty(),
            at,
            window.windowNumber(),
            None,
            0,
            1,
            pressure,
        )
        .expect("构造鼠标事件");
        nsapp.sendEvent(&event);
    }
}

/// 指针停在卡片条左边缘（触发边缘自动滚动，与真人翻看更早的卡片相同），直到滚到最旧一端。
pub(super) fn scroll_to_oldest(e: &E2e) -> E2eResult {
    let strip = e.app(|app| app.shelf.strip_screen_rect());
    let edge = Point {
        x: strip.x + 10.0,
        y: strip.y + strip.height / 2.0,
    };
    for _ in 0..200 {
        if e.app(|app| app.shelf.scroll_offset()) <= 0.0 {
            return Ok(());
        }
        e.app(|app| app.shelf.auto_scroll_toward(edge));
    }
    Err("卡片条应能滚到最旧一端".into())
}

/// 吊栏数据变化：新增一个更新的文件并按最新内容刷新吊栏（卡片条重建、回到最新一端）。
pub(super) fn shelf_changes(e: &E2e, name: &str) -> E2eResult {
    e.seed_file(name, &format!("# {name}\n正文"))?;
    e.advance_clock(1.0);
    e.app(|app| app.assistant.touch_file(name))
        .map_err(|err| format!("记访问 {name} 失败：{err}"))?;
    e.app(crate::editor::refresh_shelf);
    Ok(())
}

/// 在本组标签栏上点击 `name` 的标签（用户明确切换标签）：标签栏在当前选中窗口的标题栏里，
/// 各标签等宽排在 `NSTabBarTrackView` 内；命中视图须为标签按钮。输出：命中视图类名。
pub(super) fn click_tab(e: &E2e, name: &str, known: &[String]) -> Result<String, String> {
    let (host, in_window, hit) = tab_point(e, name, known)?;
    click_once(e, &host, in_window);
    Ok(hit)
}

/// 标签栏上 `name` 的标签中心：所在窗口（组里当前选中的窗口）、窗口坐标与该处命中视图的类名。
pub(super) fn tab_point(
    e: &E2e,
    name: &str,
    known: &[String],
) -> Result<(Retained<NSWindow>, NSPoint, String), String> {
    let tabs = tab_names(e, known);
    let index = tabs
        .iter()
        .position(|n| n == name)
        .ok_or(format!("{name} 应在标签组里，实际 {tabs:?}"))?;
    let host = e
        .app(|app| {
            let any = known.iter().find_map(|n| app.editors.window(n))?;
            any.tabGroup()?.selectedWindow()
        })
        .ok_or("应有选中的编辑标签")?;
    fn find(view: &NSView, suffix: &str) -> Option<Retained<NSView>> {
        if view.class().name().to_string_lossy().ends_with(suffix) {
            return Some(objc2::Message::retain(view));
        }
        view.subviews().iter().find_map(|sub| find(&sub, suffix))
    }
    let content = host.contentView().ok_or("编辑窗口应有内容视图")?;
    // SAFETY: 取内容视图的父视图（窗口边框视图），只读遍历其子视图。
    let frame_view = unsafe { content.superview() }.ok_or("内容视图应有父视图")?;
    let track = find(&frame_view, "NSTabBarTrackView").ok_or("标签栏应可见")?;
    let b = track.bounds();
    let width = b.size.width / tabs.len() as f64;
    let local = NSPoint::new(
        b.origin.x + width * (index as f64 + 0.5),
        b.origin.y + b.size.height / 2.0,
    );
    let in_window = track.convertPoint_toView(local, None);
    let hit = frame_view
        .hitTest(frame_view.convertPoint_fromView(in_window, None))
        .map(|v| v.class().name().to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok((host, in_window, hit))
}

/// 投递一次拖动：在 `from` 按下，经若干个 `LeftMouseDragged` 水平移动 `dx` 点后在终点抬起。
/// 与 [`click_once`] 一样在本进程内构造 NSEvent 放进本应用事件队列，由事件循环（或视图的跟踪循环）取出。
pub(super) fn drag_once(e: &E2e, window: &NSWindow, from: NSPoint, dx: f64) {
    let nsapp = NSApplication::sharedApplication(objc2::MainThreadMarker::new().unwrap());
    let now = NSProcessInfo::processInfo().systemUptime();
    let number = window.windowNumber();
    let make = |kind: NSEventType, at: NSPoint, t: f64, pressure: f32| {
        NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind,
            at,
            NSEventModifierFlags::empty(),
            t,
            number,
            None,
            0,
            1,
            pressure,
        )
        .expect("构造鼠标事件")
    };
    const STEPS: usize = 8;
    nsapp.postEvent_atStart(&make(NSEventType::LeftMouseDown, from, now, 1.0), false);
    for i in 1..=STEPS {
        let at = NSPoint::new(from.x + dx * i as f64 / STEPS as f64, from.y);
        let t = now + 0.03 * i as f64;
        nsapp.postEvent_atStart(&make(NSEventType::LeftMouseDragged, at, t, 1.0), false);
    }
    let end = NSPoint::new(from.x + dx, from.y);
    let t = now + 0.03 * (STEPS + 1) as f64;
    nsapp.postEvent_atStart(&make(NSEventType::LeftMouseUp, end, t, 0.0), false);
    e.spin(0.4);
}

/// 状态判定（任务单 15，用户故事 83/86）：批量打开后，
/// 1) 应用退到后台、再人为延迟 1.5 秒（超过旧实现的 1 秒时间窗，模拟机器卡顿时系统迟到的 key 通知），
///    系统把随之打开的标签置为 key（发出系统同一条 `NSWindowDidBecomeKeyNotification`）——不记访问；
/// 2) 用户在标签栏上点击该标签（本进程内合成的真实点击）——记一次访问。
///
/// 输入：本次打开的集合、点中项、场景里全部文件名。
pub(super) fn only_user_selection_records_access(
    e: &E2e,
    opened: &[String],
    selected: &str,
    known: &[String],
) -> E2eResult {
    let other = opened
        .iter()
        .find(|n| *n != selected)
        .cloned()
        .ok_or("测试前提：应有随之打开的文件")?;
    let window = e
        .app(|app| app.editors.window(&other))
        .ok_or(format!("{other} 应已作为标签打开"))?;
    let before = access_stamps(e);
    settle_inactive(e);
    e.spin(1.5);
    post_became_key(&window);
    e.spin(0.3);
    ensure!(
        changed(&before, &access_stamps(e)).is_empty(),
        "卡顿 1.5 秒且应用在后台时，系统把随之打开的 {other} 置为 key 不应记访问，实际变化 {:?}",
        changed(&before, &access_stamps(e))
    );

    let nsapp = NSApplication::sharedApplication(objc2::MainThreadMarker::new().unwrap());
    #[allow(deprecated)] // `activate()` 需要 macOS 14
    nsapp.activateIgnoringOtherApps(true);
    e.wait_until(2.0, |_| nsapp.isActive());
    let hit = click_tab(e, &other, known)?;
    ensure!(
        hit.ends_with("NSTabButton"),
        "标签栏上 {other} 的位置应命中标签按钮，实际 {hit}"
    );
    ensure!(
        eventually(e, 1.5, || selected_name(e, known).as_deref()
            == Some(other.as_str())),
        "点击 {other} 的标签后应选中它，实际 {:?}",
        selected_name(e, known)
    );
    // 任务单 17 起，点击标签由窗口的 sendEvent: 识别并记访问，不再依赖窗口真正成为 key，锁屏下也照常断言。
    ensure!(
        eventually(e, 1.5, || changed(&before, &access_stamps(e))
            == vec![other.clone()]),
        "用户点击 {other} 的标签后应只记它一次访问，实际变化 {:?}",
        changed(&before, &access_stamps(e))
    );
    Ok(())
}

/// 任务单 17：点中的文件打开失败（冷启动）时，组里显示的是随之打开的第一个标签。应用在后台、
/// 卡顿 1.5 秒后被激活，迟到的 key 通知让它成为 key——不记访问（屏幕锁定、窗口取不到 key 时补发系统同一条
/// 通知）；用户随后点击它的标签——记访问。输入：场景里全部文件名。
fn failed_click_shown_tab_records_nothing(e: &E2e, known: &[String]) -> E2eResult {
    e.app(actions::hide_shelf);
    let shown = selected_name(e, known).ok_or("点中文件失败后组里应有显示的标签")?;
    let window = e.app(|app| app.editors.window(&shown)).unwrap();
    e.advance_clock(1.0);
    let before = access_stamps(e);
    settle_inactive(e);
    e.spin(1.5);
    let nsapp = NSApplication::sharedApplication(objc2::MainThreadMarker::new().unwrap());
    #[allow(deprecated)] // `activate()` 需要 macOS 14
    nsapp.activateIgnoringOtherApps(true);
    if !e.wait_until(1.5, |_| window.isKeyWindow()) {
        post_became_key(&window);
    }
    e.spin(0.5);
    ensure!(
        changed(&before, &access_stamps(e)).is_empty(),
        "点中文件失败、应用在后台：激活后迟到的 key 通知让 {shown} 成为选中窗口不应记访问，实际变化 {:?}",
        changed(&before, &access_stamps(e))
    );
    let hit = click_tab(e, &shown, known)?;
    ensure!(
        hit.ends_with("NSTabButton"),
        "标签栏上 {shown} 的位置应命中标签按钮，实际 {hit}"
    );
    ensure!(
        eventually(e, 1.5, || changed(&before, &access_stamps(e))
            == vec![shown.clone()]),
        "用户点击 {shown} 的标签后应只记它一次访问，实际变化 {:?}",
        changed(&before, &access_stamps(e))
    );
    Ok(())
}

/// 反复推进事件循环直到条件成立或超时（条件里可以调用 `e.app`，与 [`E2e::wait_until`] 不同）。
pub(super) fn eventually(e: &E2e, timeout: f64, mut cond: impl FnMut() -> bool) -> bool {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs_f64(timeout);
    loop {
        if cond() {
            return true;
        }
        if std::time::Instant::now() >= deadline {
            return false;
        }
        e.spin(0.05);
    }
}
