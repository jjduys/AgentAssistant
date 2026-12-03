//! e2e 场景·骨架与示踪弹（任务单 01）：隔离数据根下，吊栏能展开、列出托管文件名，
//! 且展开时不激活本应用但吊栏成为 key 窗口（接收 ⌘V、Esc）；右键菜单以“退出 AgentAssistant”结尾；测试快捷键已注册。

use super::{ensure, E2e, E2eResult};
use crate::app::actions;
use crate::hotkeys::HotkeyRole;

pub fn run(e: &mut E2e) -> E2eResult {
    let real_root = std::env::var_os("HOME")
        .map(|home| std::path::Path::new(&home).join("Library/Application Support"));
    ensure!(
        real_root.is_none_or(|real| !e.root().path().starts_with(real)),
        "e2e 数据根必须是隔离目录，实际 {}",
        e.root().path().display()
    );
    e.clear_files()?;
    e.seed_file("b.txt", "b")?;
    e.seed_file("a.md", "# a")?;
    e.seed_file(".hidden", "x")?;

    ensure!(
        !e.app(|app| app.shelf.is_visible()),
        "启动后吊栏应为收起状态"
    );

    let mark = e.activation_mark();
    e.app(actions::toggle_shelf);
    ensure!(
        e.wait_until(1.0, |app| app.shelf.is_visible()),
        "切换后吊栏应可见"
    );
    // 非激活面板成为 key 窗口由窗口服务器异步落定：等待而不是立即断言。
    // 屏幕锁定时系统不允许任何窗口成为 key，此时降级为只验证面板声明了可成为 key 窗口。
    if e.screen_locked() {
        e.unverified(
            "吊栏展开后成为 key 窗口",
            "屏幕已锁定，降级为只验证 canBecomeKeyWindow",
        );
        ensure!(
            e.app(|app| app.shelf.can_become_key()),
            "吊栏面板应声明可成为 key 窗口（接收 ⌘V 与 Esc）"
        );
    } else {
        ensure!(
            e.wait_until(2.0, |app| app.shelf.is_key()),
            "吊栏展开后应成为 key 窗口以接收 ⌘V 与 Esc"
        );
    }
    e.spin(0.3);
    ensure!(!e.activated_since(mark), "吊栏展开不应激活本应用");
    // 无访问记录时按文件时间排序，同刻创建的顺序不定，这里只断言集合。
    let mut titles = e.app(|app| app.shelf.card_titles());
    titles.sort();
    ensure!(
        titles == ["a.md", "b.txt"],
        "卡片应为存储目录中的可见文件名，实际 {titles:?}"
    );
    let panel = e.app(|app| app.shelf.panel_traits());
    ensure!(panel.non_activating, "吊栏应为非激活面板");
    ensure!(!panel.hides_on_deactivate, "吊栏不应随失活隐藏");
    ensure!(panel.joins_all_spaces, "吊栏应在所有桌面空间可见");
    ensure!(panel.full_screen_auxiliary, "吊栏应能浮在全屏应用之上");
    ensure!(
        panel.level >= 3,
        "吊栏层级应不低于 floating，实际 {}",
        panel.level
    );

    let menu = e.app(|app| app.menu.titles());
    ensure!(
        menu.last().map(String::as_str) == Some("退出 AgentAssistant"),
        "右键菜单应以退出项结尾，实际 {menu:?}"
    );
    ensure!(
        e.app(|app| app.hotkeys.is_registered(HotkeyRole::Shelf)),
        "测试用吊栏快捷键应注册成功"
    );

    e.app(actions::toggle_shelf);
    ensure!(
        e.wait_until(1.0, |app| !app.shelf.is_visible()),
        "再次切换后吊栏应收起"
    );
    Ok(())
}
