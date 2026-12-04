//! e2e 场景·系统自动选中的标签不记访问（任务单 17，规格“v1.4 增量”）。
//!
//! 在装配好的真实应用与真实窗口里：
//! 1. 关闭选中的标签后，系统自动选中相邻标签——不记访问；用户随后点击该标签（本进程内合成的真实点击，
//!    命中标签栏上的 `NSTabButton`）——记访问；
//! 2. 再关闭一次，新的自动选中标签不记访问；用户点击另一个标签——只记它（键盘切换不记访问，见 `click_only.rs`）；
//! 3. 在吊栏点 × 移出正在显示的文件后，系统自动选中相邻标签——不记访问；用户随后点击该标签——记访问；
//! 4. 关闭后一直没有 key 通知（吊栏是 key）：不补发通知、只推进事件泵——自动选中的标签不记访问，
//!    之后用户点击标签仍记访问（任务单 18）。
//!
//! 断言一律读 `.access-history.json`（受控时钟每步推进 1 秒，记访问必然改变时间值）。
//! 屏幕锁定时窗口无法真正成为 key：自动选中后补发系统同一条 `NSWindowDidBecomeKeyNotification`
//! （走窗口代理的完整路径）。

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
    remove_after_auto_select(e)?;
    close_all(e);
    close_without_key_notification(e)
}

/// ④ 关闭后一直没有 key 通知（吊栏是 key 窗口）：不补发通知、只推进事件泵。系统自动选中的标签不记访问；
/// 之后用户点击另一个标签——只记它；再点击被自动选中的标签——只记它（任务单 18 第 3 项）。
fn close_without_key_notification(e: &E2e) -> E2eResult {
    let four = names(&["f1.md", "f2.md", "f3.md", "f4.md"]);
    prepare(e, &four)?;
    open_each(e, &four)?;
    expand_shelf(e)?;
    let closing = e
        .app(|app| app.editors.window("f4.md"))
        .ok_or("f4.md 应已打开")?;
    ensure!(
        !closing.isKeyWindow(),
        "测试前提：吊栏展开后 f4.md 不应是 key 窗口"
    );
    e.advance_clock(1.0);
    let before = access_stamps(e);
    user_closes(e, "f4.md")?;
    let mut rest = four.clone();
    rest.retain(|n| n != "f4.md");
    let picked = selected_name(e, &rest).ok_or("关闭后应有被自动选中的标签")?;
    let picked_window = e.app(|app| app.editors.window(&picked)).unwrap();
    // 只推进事件泵（事件泵每 0.1 秒一次），不补发任何 key 通知。
    e.spin(0.6);
    ensure!(
        !picked_window.isKeyWindow(),
        "测试前提：吊栏仍是 key 时被自动选中的 {picked} 不应成为 key"
    );
    ensure!(
        changed(&before, &access_stamps(e)).is_empty(),
        "关闭后一直没有 key 通知：系统自动选中的 {picked} 不应记访问，实际变化 {:?}",
        changed(&before, &access_stamps(e))
    );
    let other = rest
        .iter()
        .find(|n| **n != picked)
        .cloned()
        .ok_or("应有另一个标签")?;
    user_click_records(e, &other, &rest)?;
    user_click_records(e, &picked, &rest)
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

/// ①② 关闭选中标签 → 相邻标签被系统选中不记访问；用户点击它记访问；再关一次，用户点击另一个标签只记它。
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
    // 用户点击另一个标签：只记它（键盘切换标签不记访问，见 `click_only.rs`）。
    let other = tab_names(e, &four)
        .into_iter()
        .find(|n| *n != picked)
        .ok_or("应有另一个标签")?;
    user_click_records(e, &other, &four)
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
