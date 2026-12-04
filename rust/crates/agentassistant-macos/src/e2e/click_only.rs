//! e2e 场景·编辑窗口内只认鼠标点击标签记访问（任务单 18，规格“v1.5 增量”）。
//!
//! 在装配好的真实应用与真实窗口里（点击、拖动都是本进程内构造的 NSEvent，经事件队列分发）：
//! 1. 鼠标点击已选中的标签——记访问；点击另一个标签——只记它；
//! 2. 键盘切换标签（合成 ⌃Tab / ⌃⇧Tab 按键；以及菜单“显示下一个/上一个标签”对应的
//!    `selectNextTab:` / `selectPreviousTab:` 动作）——不记访问。合成按键没有切换标签时登记为未验证项，
//!    不拿菜单动作顶替；
//! 3. 拖动标签（按下后移动再抬起）——不记访问；
//! 4. 应用重新激活、点进编辑区使窗口成为 key——不记访问；
//! 5. 编辑内容自动保存——按存储规则记访问（不变）。
//!
//! 断言一律读 `.access-history.json`（受控时钟每步推进 1 秒，记访问必然改变时间值）。
//! 窗口无法真正成为 key（屏幕锁定等）时，改发系统同一条 `NSWindowDidBecomeKeyNotification` 并登记未验证项。

use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSEventType, NSWindow};
use objc2_foundation::{NSPoint, NSProcessInfo, NSString};

use super::open_edit::settle_inactive;
use super::single_click::{
    access_stamps, changed, click_once, click_tab, close_all, drag_once, eventually, expand_shelf,
    post_became_key, prepare, selected_name, tab_names, tab_point,
};
use super::{ensure, E2e, E2eResult};
use crate::app::actions;

pub fn run(e: &mut E2e) -> E2eResult {
    let result = scenarios(e);
    close_all(e);
    e.app(actions::hide_shelf);
    e.resume_clock();
    let _ = e.clear_files();
    settle_inactive(e);
    result
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

fn scenarios(e: &mut E2e) -> E2eResult {
    let four = names(&["f1.md", "f2.md", "f3.md", "f4.md"]);
    prepare(e, &four)?;
    for name in &four {
        e.app(|app| crate::editor::open_file(app, name));
        ensure!(
            e.wait_until(1.5, |app| app.editors.has_window(name)),
            "打开 {name} 失败"
        );
        e.advance_clock(1.0);
    }
    e.spin(0.3);
    ensure!(
        tab_names(e, &four) == four && selected_name(e, &four).as_deref() == Some("f4.md"),
        "测试前提：标签应为 {four:?} 且选中 f4.md，实际 {:?} 选中 {:?}",
        tab_names(e, &four),
        selected_name(e, &four)
    );

    click_selected_tab_records(e, &four)?;
    click_other_tab_records(e, &four)?;
    keyboard_switch_records_nothing(e, &four)?;
    drag_tab_records_nothing(e, &four)?;
    reactivation_records_nothing(e, &four)?;
    click_into_editor_records_nothing(e, &four)?;
    save_still_records(e, &four)
}

/// 推进受控时钟 1 秒后取访问记录快照（之后任何一次记访问都会改变时间值）。
fn snapshot(e: &E2e) -> std::collections::BTreeMap<String, String> {
    e.advance_clock(1.0);
    access_stamps(e)
}

/// 断言自 `before` 以来访问记录恰好只有 `expected` 变化（`expected` 为空即没有任何变化）。
/// 等待至多 1.5 秒让事件处理完；期望为空时再多推进 0.3 秒，确认迟到的通知也没有记访问。
fn expect_changed(
    e: &E2e,
    before: &std::collections::BTreeMap<String, String>,
    expected: &[&str],
    what: &str,
) -> E2eResult {
    let expected: Vec<String> = expected.iter().map(|s| s.to_string()).collect();
    if expected.is_empty() {
        e.spin(0.3);
    }
    let ok = eventually(e, 1.5, || changed(before, &access_stamps(e)) == expected);
    ensure!(
        ok,
        "{what}：访问记录应只变化 {expected:?}，实际变化 {:?}",
        changed(before, &access_stamps(e))
    );
    Ok(())
}

/// 1a 鼠标点击已选中的标签（不会切换标签、也不会再发 key 通知）——记访问。
fn click_selected_tab_records(e: &E2e, known: &[String]) -> E2eResult {
    let before = snapshot(e);
    let hit = click_tab(e, "f4.md", known)?;
    ensure!(
        hit.ends_with("NSTabButton"),
        "标签栏上 f4.md 的位置应命中标签按钮，实际 {hit}"
    );
    expect_changed(e, &before, &["f4.md"], "鼠标点击已选中的 f4.md 标签")
}

/// 1b 鼠标点击另一个标签——选中它并只记它一次。
fn click_other_tab_records(e: &E2e, known: &[String]) -> E2eResult {
    let before = snapshot(e);
    click_tab(e, "f2.md", known)?;
    ensure!(
        eventually(e, 1.5, || selected_name(e, known).as_deref()
            == Some("f2.md")),
        "点击 f2.md 的标签后应选中它，实际 {:?}",
        selected_name(e, known)
    );
    expect_changed(e, &before, &["f2.md"], "鼠标点击 f2.md 的标签")
}

/// 等窗口真正成为 key；做不到（屏幕锁定等）时改发系统同一条 key 通知，并把“真实成为 key”登记为未验证。
fn became_key_or_post(e: &E2e, window: &NSWindow, item: &str) {
    if !e.screen_locked() && e.wait_until(1.5, |_| window.isKeyWindow()) {
        return;
    }
    e.unverified(
        &format!("{item}（真实成为 key）"),
        "窗口未能真正成为 key，改发 NSWindowDidBecomeKeyNotification",
    );
    post_became_key(window);
}

/// 2 键盘切换标签——不记访问。
fn keyboard_switch_records_nothing(e: &E2e, known: &[String]) -> E2eResult {
    // 真实键盘路径：向选中窗口投递合成的 ⌃⇧Tab / ⌃Tab 按键。
    let before = snapshot(e);
    let start = selected_name(e, known).ok_or("应有选中标签")?;
    let host = e.app(|app| app.editors.window(&start)).unwrap();
    became_key_or_post(e, &host, "键盘切换标签前选中窗口");
    post_ctrl_tab(&host, false);
    e.spin(0.4);
    let after = selected_name(e, known);
    if after.as_deref() == Some(start.as_str()) {
        e.unverified(
            "键盘 ⌃Tab / ⌃⇧Tab 切换标签不记访问（真实键盘路径）",
            "合成 ⌃⇧Tab 按键没有切换标签（本应用没有“窗口”菜单），真实键盘路径未执行",
        );
    } else {
        let now = after.unwrap_or_default();
        let window = e.app(|app| app.editors.window(&now)).unwrap();
        became_key_or_post(e, &window, "键盘切换后的标签");
        expect_changed(
            e,
            &before,
            &[],
            &format!("合成 ⌃⇧Tab 从 {start} 切到 {now}"),
        )?;
        post_ctrl_tab(&window, true);
        e.spin(0.4);
        expect_changed(e, &before, &[], "合成 ⌃Tab 切回")?;
    }

    // 菜单“显示下一个/上一个标签”的动作（⌃Tab / ⌘⇧] 在标准“窗口”菜单里对应的动作）。
    let before = snapshot(e);
    let start = selected_name(e, known).ok_or("应有选中标签")?;
    let host = e.app(|app| app.editors.window(&start)).unwrap();
    host.selectPreviousTab(None);
    e.spin(0.3);
    let now = selected_name(e, known).ok_or("应有选中标签")?;
    ensure!(now != start, "selectPreviousTab: 后应离开 {start}");
    let window = e.app(|app| app.editors.window(&now)).unwrap();
    became_key_or_post(e, &window, "菜单动作切换后的标签");
    expect_changed(
        e,
        &before,
        &[],
        &format!("selectPreviousTab: 从 {start} 切到 {now}"),
    )?;
    window.selectNextTab(None);
    e.spin(0.3);
    let back = e.app(|app| app.editors.window(&start)).unwrap();
    became_key_or_post(e, &back, "菜单动作切回的标签");
    ensure!(
        selected_name(e, known).as_deref() == Some(start.as_str()),
        "selectNextTab: 后应切回 {start}"
    );
    expect_changed(e, &before, &[], &format!("selectNextTab: 切回 {start}"))
}

/// 向窗口投递一次合成的 ⌃Tab（`forward`）或 ⌃⇧Tab 按键（按下与抬起）。
fn post_ctrl_tab(window: &NSWindow, forward: bool) {
    let nsapp = NSApplication::sharedApplication(objc2::MainThreadMarker::new().unwrap());
    let mut flags = NSEventModifierFlags::Control;
    if !forward {
        flags |= NSEventModifierFlags::Shift;
    }
    let tab = NSString::from_str("\t");
    let now = NSProcessInfo::processInfo().systemUptime();
    for kind in [NSEventType::KeyDown, NSEventType::KeyUp] {
        if let Some(event) = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            kind, NSPoint::ZERO, flags, now, window.windowNumber(), None, &tab, &tab, false, 48,
        ) {
            nsapp.postEvent_atStart(&event, false);
        }
    }
}

/// 3 拖动标签（在标签上按下、水平移动 260 点——超过一个标签宽——后抬起）——不记访问；拖动结束后再点击它才记。
fn drag_tab_records_nothing(e: &E2e, known: &[String]) -> E2eResult {
    let order = tab_names(e, known);
    let first = order.first().cloned().ok_or("应有标签")?;
    let before = snapshot(e);
    let (host, at, hit) = tab_point(e, &first, known)?;
    ensure!(
        hit.ends_with("NSTabButton"),
        "标签栏上 {first} 的位置应命中标签按钮，实际 {hit}"
    );
    drag_once(e, &host, at, 260.0);
    let reordered = tab_names(e, known);
    println!("e2e: 拖动标签 {first}：拖动前 {order:?}，拖动后 {reordered:?}");
    if reordered == order {
        e.unverified(
            "拖动标签调整顺序不记访问（真实调整顺序）",
            "合成的拖动没有让标签换位，只验证了“按下后移动”不算点击",
        );
    }
    expect_changed(e, &before, &[], &format!("拖动 {first} 的标签"))?;
    // 拖动之后的普通点击仍照常记访问（拖动没有留下会吞掉点击的状态）。
    let target = selected_name(e, known).ok_or("应有选中标签")?;
    let before = snapshot(e);
    click_tab(e, &target, known)?;
    expect_changed(
        e,
        &before,
        &[&target],
        &format!("拖动后鼠标点击 {target} 的标签"),
    )
}

/// 4a 应用退到后台再重新激活（选中标签重新成为 key）——不记访问。
fn reactivation_records_nothing(e: &E2e, known: &[String]) -> E2eResult {
    let shown = selected_name(e, known).ok_or("应有选中标签")?;
    let window = e.app(|app| app.editors.window(&shown)).unwrap();
    settle_inactive(e);
    let before = snapshot(e);
    let nsapp = NSApplication::sharedApplication(objc2::MainThreadMarker::new().unwrap());
    #[allow(deprecated)] // `activate()` 需要 macOS 14
    nsapp.activateIgnoringOtherApps(true);
    became_key_or_post(e, &window, "应用重新激活");
    expect_changed(
        e,
        &before,
        &[],
        &format!("应用重新激活、{shown} 重新成为 key"),
    )
}

/// 4b 吊栏展开（吊栏是 key）后用户点进编辑区，编辑窗口成为 key——不记访问。
fn click_into_editor_records_nothing(e: &E2e, known: &[String]) -> E2eResult {
    let shown = selected_name(e, known).ok_or("应有选中标签")?;
    let window = e.app(|app| app.editors.window(&shown)).unwrap();
    expand_shelf(e)?;
    let before = snapshot(e);
    let view = e
        .app(|app| app.editors.text_view(&shown))
        .ok_or(format!("{shown} 应有文本视图"))?;
    let b = objc2_app_kit::NSView::bounds(&view);
    let local = NSPoint::new(b.size.width / 2.0, 40.0);
    let in_window = view.convertPoint_toView(local, None);
    click_once(e, &window, in_window);
    became_key_or_post(e, &window, "点进编辑区");
    e.app(actions::hide_shelf);
    expect_changed(
        e,
        &before,
        &[],
        &format!("点进 {shown} 的编辑区使窗口成为 key"),
    )
}

/// 5 编辑内容自动保存——按存储规则记访问（规格 v1.5“不变的部分”）。
fn save_still_records(e: &E2e, known: &[String]) -> E2eResult {
    let shown = selected_name(e, known).ok_or("应有选中标签")?;
    let before = snapshot(e);
    let view = e
        .app(|app| app.editors.text_view(&shown))
        .ok_or(format!("{shown} 应有文本视图"))?;
    view.setString(&NSString::from_str("改动后的正文"));
    view.didChangeText();
    let path = e.root().files_dir().join(&shown);
    ensure!(
        e.wait_until(2.0, |_| std::fs::read_to_string(&path)
            .is_ok_and(|t| t == "改动后的正文")),
        "{shown} 的改动应自动保存"
    );
    expect_changed(e, &before, &[&shown], &format!("编辑 {shown} 后自动保存"))
}
