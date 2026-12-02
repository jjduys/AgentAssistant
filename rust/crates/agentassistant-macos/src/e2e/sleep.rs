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
