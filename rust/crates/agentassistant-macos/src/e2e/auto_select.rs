//! e2e 场景·系统自动选中的标签不记访问（任务单 17，规格“v1.4 增量”）。
//!
//! 在装配好的真实应用与真实窗口里：
//! 1. 关闭选中的标签后，系统自动选中相邻标签——不记访问；用户随后点击该标签（本进程内合成的真实点击，
//!    命中标签栏上的 `NSTabButton`）——记访问；
//! 2. 自动选中的标签经键盘切换（⌃Tab 一类，标签栏的“下一个/上一个标签”动作）离开再回来——按用户选中记访问；
//! 3. 在吊栏点 × 移出正在显示的文件后，系统自动选中相邻标签——不记访问；用户随后点击该标签——记访问。
//!
//! 断言一律读 `.access-history.json`（受控时钟每步推进 1 秒，记访问必然改变时间值）。
//! 屏幕锁定时窗口无法真正成为 key：自动选中后补发系统同一条 `NSWindowDidBecomeKeyNotification`
//! （走窗口代理的完整路径）；键盘切换依赖真实 key，锁屏时记未验证。

use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSEventType, NSWindow};
use objc2_foundation::{NSPoint, NSProcessInfo, NSString};

use super::open_edit::settle_inactive;
use super::single_click::{
    access_stamps, changed, click_tab, close_all, eventually, expand_shelf, post_became_key,
    prepare, selected_name, tab_names,
};
use super::{ensure, E2e, E2eResult};
use crate::app::actions;

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

pub fn run(e: &mut E2e) -> E2eResult {
    let result = scenarios(e);
    close_all(e);
    e.app(actions::hide_shelf);
    e.resume_clock();
    let _ = e.clear_files();
    settle_inactive(e);
    result
}

fn scenarios(e: &mut E2e) -> E2eResult {
    close_after_auto_select(e)?;
    close_all(e);
    remove_after_auto_select(e)
}

/// 依次以用户方式打开（单个打开，各自选中并记访问），每次推进受控时钟 1 秒。
fn open_each(e: &E2e, list: &[String]) -> E2eResult {
    for name in list {
        e.app(|app| crate::editor::open_file(app, name));
        ensure!(
            e.wait_until(1.5, |app| app.editors.has_window(name)),
            "打开 {name} 失败"
        );
        e.advance_clock(1.0);
    }
    e.spin(0.3);
    Ok(())
}

/// 用户关闭 `name` 的标签（与 ⌘W 同一入口 `performClose:`），等窗口离开窗口表。
fn user_closes(e: &E2e, name: &str) -> E2eResult {
    let window = e
        .app(|app| app.editors.window(name))
        .ok_or(format!("{name} 应已打开"))?;
    window.performClose(None);
    ensure!(
        e.wait_until(2.0, |app| !app.editors.has_window(name)),
        "关闭 {name} 后应从窗口表移除"
    );
    Ok(())
}

/// 关闭 / 移出后系统自动选中的标签：断言存在且不是被关的那个；补发一次系统 key 通知（锁屏时 key 不会
/// 真的发生），推进事件循环后断言访问记录没有任何变化。输出：被自动选中的文件名。
fn auto_selected_records_nothing(
    e: &E2e,
    gone: &str,
    known: &[String],
    before: &std::collections::BTreeMap<String, String>,
    how: &str,
) -> Result<String, String> {
    let picked = selected_name(e, known).ok_or(format!("{how}后应有被自动选中的标签"))?;
    ensure!(picked != gone, "{how}后 {gone} 不应仍是选中标签");
    e.spin(0.5);
    if let Some(window) = e.app(|app| app.editors.window(&picked)) {
        post_became_key(&window);
    }
    e.spin(0.3);
    ensure!(
        changed(before, &access_stamps(e)).is_empty(),
        "{how}后系统自动选中的 {picked} 不应记访问，实际变化 {:?}",
        changed(before, &access_stamps(e))
    );
    Ok(picked)
}

/// 用户点击 `name` 的标签后，只有它记一次访问。
fn user_click_records(e: &E2e, name: &str, known: &[String]) -> E2eResult {
    e.advance_clock(1.0);
    let before = access_stamps(e);
    let hit = click_tab(e, name, known)?;
    ensure!(
        hit.ends_with("NSTabButton"),
        "标签栏上 {name} 的位置应命中标签按钮，实际 {hit}"
    );
    ensure!(
        eventually(e, 1.5, || changed(&before, &access_stamps(e))
            == vec![name.to_string()]),
        "用户点击 {name} 的标签后应只记它一次访问，实际变化 {:?}",
        changed(&before, &access_stamps(e))
    );
    Ok(())
}

/// 键盘切换标签：在当前选中窗口上投递一次合成的 ⌃Tab（⌃⇧Tab）按键；若本应用没有把它映射为切换标签，
/// 改为发送同一快捷键在标准“窗口”菜单里对应的动作 `selectNextTab:` / `selectPreviousTab:`。
/// 输出：实际走的路径说明。
fn keyboard_switch(e: &E2e, host: &NSWindow, forward: bool, known: &[String]) -> String {
    let before = selected_name(e, known);
    let nsapp = NSApplication::sharedApplication(objc2::MainThreadMarker::new().unwrap());
    let mut flags = NSEventModifierFlags::Control;
    if !forward {
        flags |= NSEventModifierFlags::Shift;
    }
    let tab = NSString::from_str("\t");
    let now = NSProcessInfo::processInfo().systemUptime();
    for kind in [NSEventType::KeyDown, NSEventType::KeyUp] {
        if let Some(event) = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            kind, NSPoint::ZERO, flags, now, host.windowNumber(), None, &tab, &tab, false, 48,
        ) {
            nsapp.postEvent_atStart(&event, false);
        }
    }
    e.spin(0.3);
    if selected_name(e, known) != before {
        return "合成 ⌃Tab 按键".into();
    }
    if forward {
        host.selectNextTab(None);
    } else {
        host.selectPreviousTab(None);
    }
    e.spin(0.3);
    "selectNextTab:/selectPreviousTab: 动作（合成 ⌃Tab 未切换标签）".into()
}

/// ①② 关闭选中标签 → 相邻标签被系统选中不记访问；用户点击它记访问；键盘切换离开再回来记访问。
fn close_after_auto_select(e: &E2e) -> E2eResult {
    let four = names(&["f1.md", "f2.md", "f3.md", "f4.md"]);
    prepare(e, &four)?;
    open_each(e, &four)?;
    ensure!(
        tab_names(e, &four) == four && selected_name(e, &four).as_deref() == Some("f4.md"),
        "测试前提：标签应为 {four:?} 且选中 f4.md，实际 {:?} 选中 {:?}",
        tab_names(e, &four),
        selected_name(e, &four)
    );

    // ① 关闭选中的 f4.md：相邻标签被系统自动选中，不记访问。
    e.advance_clock(1.0);
    let before = access_stamps(e);
    user_closes(e, "f4.md")?;
    let picked = auto_selected_records_nothing(e, "f4.md", &four, &before, "关闭选中的标签")?;
    // 用户随后点击该（已是选中的）标签：记访问。
    user_click_records(e, &picked, &four)?;

    // ② 再关闭选中的标签，新的相邻标签被自动选中；用键盘切到别的标签再切回来：按用户选中记访问。
    e.advance_clock(1.0);
    let before = access_stamps(e);
    user_closes(e, &picked)?;
    let picked = auto_selected_records_nothing(e, &picked, &four, &before, "再次关闭选中的标签")?;
    let host = e
        .app(|app| app.editors.window(&picked))
        .ok_or("自动选中的标签应有窗口")?;
    if e.screen_locked() || !e.wait_until(1.5, |_| host.isKeyWindow()) {
        e.unverified(
            "键盘切换回自动选中的标签后记访问",
            "窗口无法成为 key（屏幕锁定等）",
        );
        return Ok(());
    }
    let away = keyboard_switch(e, &host, false, &four);
    let other = selected_name(e, &four).ok_or("键盘切换后应有选中标签")?;
    ensure!(other != picked, "键盘切换后应离开 {picked}（{away}）");
    let window: Retained<NSWindow> = e.app(|app| app.editors.window(&other)).unwrap();
    e.wait_until(1.5, |_| window.isKeyWindow());
    e.advance_clock(1.0);
    let before = access_stamps(e);
    let back = keyboard_switch(e, &window, true, &four);
    println!("e2e: 键盘切换标签经 {back}");
    ensure!(
        selected_name(e, &four).as_deref() == Some(picked.as_str()),
        "键盘切回后应选中 {picked}，实际 {:?}",
        selected_name(e, &four)
    );
    ensure!(
        eventually(e, 1.5, || changed(&before, &access_stamps(e))
            == vec![picked.clone()]),
        "键盘切回自动选中的 {picked} 后应按用户选中记一次访问，实际变化 {:?}",
        changed(&before, &access_stamps(e))
    );
    Ok(())
}

/// ③ 吊栏点 × 移出正在显示的文件 → 相邻标签被系统选中不记访问；用户点击它记访问。
fn remove_after_auto_select(e: &E2e) -> E2eResult {
    let three = names(&["f1.md", "f2.md", "f3.md"]);
    prepare(e, &three)?;
    open_each(e, &three)?;
    ensure!(
        selected_name(e, &three).as_deref() == Some("f3.md"),
        "测试前提：应选中 f3.md，实际 {:?}",
        selected_name(e, &three)
    );
    expand_shelf(e)?;
    e.advance_clock(1.0);
    let before = access_stamps(e);
    e.app(|app| {
        app.shelf
            .cards()
            .iter()
            .find(|c| c.title() == "f3.md")
            .map(|c| c.click_close())
    })
    .ok_or("吊栏上应有 f3.md 卡片")?;
    ensure!(
        e.wait_until(2.0, |app| !app.editors.has_window("f3.md")),
        "点 × 移出后 f3.md 的窗口应关闭"
    );
    // 用户离开吊栏（收起），编辑窗口重新取得 key。
    e.app(actions::hide_shelf);
    let mut after_known = three.clone();
    after_known.retain(|n| n != "f3.md");
    let picked = auto_selected_records_nothing(
        e,
        "f3.md",
        &after_known,
        &before,
        "点 × 移出正在显示的文件",
    )?;
    user_click_records(e, &picked, &after_known)
}
