//! e2e 场景·永不睡眠（任务单 06）：内存 pmset 后端下，右键菜单前 5 项结构正确；
//! 已关闭 → 点击开关 → 已开启 → 外部改回 → 刷新 → 已关闭。

use super::{ensure, E2e, E2eResult};
use crate::ports::e2e_power;
use crate::sleep_menu;

/// 等菜单顶部状态行变成给定文案。
fn wait_status(e: &E2e, title: &str) -> E2eResult {
    let reached = e.wait_until(5.0, |app| {
        app.menu.titles().first().map(String::as_str) == Some(title)
    });
    ensure!(
        reached,
        "状态行应变为“{title}”，实际 {:?}",
        e.app(|app| app.menu.titles())
    );
    Ok(())
}

pub fn run(e: &mut E2e) -> E2eResult {
    let power = e2e_power();
    power.set_externally(false);

    // 启动即读取：内存后端为关闭。
    wait_status(e, "永不睡眠：已关闭")?;
    let titles = e.app(|app| app.menu.titles());
    ensure!(
        titles[..5] == ["永不睡眠：已关闭", "-", "开启永不睡眠", "刷新状态", "-"],
        "菜单前 5 项结构不符，实际 {titles:?}"
    );
    ensure!(
        titles.last().map(String::as_str) == Some("退出 AgentAssistant"),
        "菜单应以退出项结尾，实际 {titles:?}"
    );

    // 点击开关：后台执行后变为已开启，开关文案翻转。
    e.app(sleep_menu::toggle);
    wait_status(e, "永不睡眠：已开启")?;
    ensure!(power.is_enabled(), "内存后端应已开启");
    let titles = e.app(|app| app.menu.titles());
    ensure!(titles[2] == "关闭永不睡眠", "开关项应翻转，实际 {titles:?}");

    // 外部改回后，点“刷新状态”同步。
    power.set_externally(false);
    e.app(sleep_menu::refresh);
    wait_status(e, "永不睡眠：已关闭")?;
    ensure!(
        e.app(|app| app.menu.titles())[2] == "开启永不睡眠",
        "开关项应回到“开启永不睡眠”"
    );
    ensure!(
        e.app(|app| !app.assistant.sleep_is_working()),
        "结束后不应处于工作中"
    );
    Ok(())
}

/// 睡眠状态周期性刷新（含“工作中”来回切换）只原地更新菜单项，不替换菜单对象：
/// 菜单打开时被替换会被 muda 取消跟踪、强制关闭（审查 H1）。同时文案与可用状态仍要正确更新。
pub fn run_in_place(e: &mut E2e) -> E2eResult {
    let power = e2e_power();
    power.set_externally(false);
    e.app(sleep_menu::refresh);
    wait_status(e, "永不睡眠：已关闭")?;
    ensure!(
        e.wait_until(5.0, |app| !app.assistant.sleep_is_working()),
        "起点应回到空闲"
    );
    let rebuilds = e.app(|app| app.menu_rebuilds);

    // 点击开关：刚发出时处于“工作中”，开关与刷新两项禁用；完成后文案翻转、两项恢复可用。
    e.app(sleep_menu::toggle);
    ensure!(
        e.app(|app| (app.menu.enabled_at(2), app.menu.enabled_at(3))) == (Some(false), Some(false)),
        "工作中开关与刷新应禁用"
    );
    wait_status(e, "永不睡眠：已开启")?;
    let (titles, enabled) = e.app(|app| (app.menu.titles(), app.menu.enabled_at(2)));
    ensure!(titles[2] == "关闭永不睡眠", "开关项应翻转，实际 {titles:?}");
    ensure!(enabled == Some(true), "完成后开关应可用");

    // 外部改回，连续两次手动刷新 + 等满一个 5 秒周期（周期刷新每次都会 工作中→空闲）。
    power.set_externally(false);
    e.app(sleep_menu::refresh);
    wait_status(e, "永不睡眠：已关闭")?;
    e.spin(5.5);
    ensure!(
        e.wait_until(5.0, |app| !app.assistant.sleep_is_working()),
        "周期刷新结束后应回到空闲"
    );
    let (titles, enabled) = e.app(|app| (app.menu.titles(), app.menu.enabled_at(3)));
    ensure!(
        titles[2] == "开启永不睡眠",
        "开关项应回到“开启永不睡眠”，实际 {titles:?}"
    );
    ensure!(enabled == Some(true), "空闲时刷新项应可用");
    let now = e.app(|app| app.menu_rebuilds);
    ensure!(
        now == rebuilds,
        "睡眠状态刷新不应重建右键菜单（打开中的菜单会被强制关闭）：重建了 {} 次",
        now - rebuilds
    );
    Ok(())
}
