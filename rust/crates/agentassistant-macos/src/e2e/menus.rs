//! e2e 场景·完整菜单、关于、退出保护、`--show`（任务单 10）。
//!
//! 断言读取真实 muda/NSMenu 对象与应用委托：右键菜单完整顺序与标题（含快捷键与“（全局快捷键不可用）”后缀、
//! 状态行 tooltip）、应用主菜单结构、“关于”文案（非交互模式记录）、退出保护两种情况（经应用委托的
//! `applicationShouldTerminate`，与 ⌘Q 同一路径）、关闭最后窗口不退出、Reopen 展开吊栏、`--show`。
//! 经右键菜单退出时退出保护仍生效（真实菜单项动作）；“经菜单真实退出”在子进程里验证（`--e2e-quit`，
//! 见 `e2e/quit.rs` 与 `scripts/e2e-quit.sh`）。真实模态“关于”窗口、Finder 打开存储目录列入人工清单。

use std::os::unix::fs::PermissionsExt;

use objc2_app_kit::{
    NSApplication, NSApplicationDelegate, NSApplicationTerminateReply, NSWindowDelegate,
};

use super::{ensure, E2e, E2eResult};
use crate::add_files;
use crate::app::{self, actions};
use crate::dialogs;
use crate::editor;
use crate::hotkeys::HotkeyRole;
use crate::launch::LaunchOptions;

/// 菜单项标题里 e2e 测试快捷键的显示（F17/F18/F19 + ⌃⌥⌘）。
const SHELF_SUFFIX: &str = "（⌃⌥⌘F17）";
const LATEST_SUFFIX: &str = "（⌃⌥⌘F18）";
const CLIPBOARD_SUFFIX: &str = "（⌃⌥⌘F19）";
const UNAVAILABLE: &str = "（全局快捷键不可用）";

pub fn run(e: &mut E2e) -> E2eResult {
    context_menu_order(e)?;
    context_menu_unavailable_suffix(e)?;
    main_menu_structure(e)?;
    about_text(e)?;
    quit_protection_sleep_busy(e)?;
    quit_protection_save_failure(e)?;
    busy_borrow_terminate(e)?;
    busy_borrow_close(e)?;
    menu_quit_protection(e)?;
    window_lifecycle(e)?;
    show_option(e)?;
    Ok(())
}

fn context_menu_order(e: &E2e) -> E2eResult {
    // 睡眠状态在后台读取后才稳定；等它读完。
    ensure!(
        e.wait_until(5.0, |app| !app.assistant.sleep_is_working()),
        "永不睡眠读取应已结束"
    );
    e.app(|app| app.refresh_menu());
    let titles = e.app(|app| app.menu.titles());
    let status = e.app(|app| app.assistant.sleep_status_title().to_string());
    let toggle = e.app(|app| app.assistant.sleep_toggle_title().to_string());
    let expected: Vec<String> = [
        status.as_str(),
        "-",
        toggle.as_str(),
        "刷新状态",
        "-",
        &format!("展开 / 收起挂载线{SHELF_SUFFIX}"),
        &format!("打开最近访问文件{LATEST_SUFFIX}"),
        &format!("打开剪贴板历史{CLIPBOARD_SUFFIX}"),
        "-",
        "新建",
        "导入文件…",
        "-",
        "打开存储目录",
        "设置…",
        "关于 AgentAssistant",
        "-",
        "退出 AgentAssistant",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    ensure!(
        titles == expected,
        "右键菜单顺序与标题不符\n实际 {titles:?}\n期望 {expected:?}"
    );
    ensure!(
        e.app(|app| app.menu.submenu_titles("新建"))
            == ["MD 文档", "TXT 文档", "JSON 文档", "XML 文档", "CSV 文档"],
        "“新建”子菜单不符"
    );
    for title in [
        "打开存储目录",
        "设置…",
        "关于 AgentAssistant",
        "退出 AgentAssistant",
    ] {
        ensure!(
            e.app(|app| app.menu.action_by_title(title)).is_some(),
            "菜单项“{title}”应可点击"
        );
    }
    // 状态行 tooltip：与核心给出的文案一致且非空（原生 NSMenuItem 提示）。
    let tooltip = e.app(|app| app.menu.tooltip_at(0));
    let want = e.app(|app| app.assistant.sleep_status_tooltip());
    ensure!(!want.is_empty(), "核心状态行提示不应为空");
    ensure!(
        tooltip.as_deref() == Some(want.as_str()),
        "状态行 tooltip 应为 {want:?}，实际 {tooltip:?}"
    );
    // 菜单栏图标提示带触发角与快捷键。
    let tray = e.app(|app| app.tray_tooltip());
    ensure!(
        tray.contains("左上角展开") && tray.contains("⌃⌥Space 展开 / 收起"),
        "图标提示不符：{tray}"
    );
    Ok(())
}

fn context_menu_unavailable_suffix(e: &E2e) -> E2eResult {
    // 暂停全部快捷键（与设置窗口打开期间相同）：三项都追加“（全局快捷键不可用）”。
    e.app(|app| {
        app.hotkeys.suspend();
        app.refresh_menu();
    });
    let titles = e.app(|app| app.menu.titles());
    let marked: Vec<&String> = titles.iter().filter(|t| t.ends_with(UNAVAILABLE)).collect();
    ensure!(
        titles.contains(&format!("展开 / 收起挂载线{SHELF_SUFFIX}{UNAVAILABLE}"))
            && titles.contains(&format!("打开最近访问文件{LATEST_SUFFIX}{UNAVAILABLE}"))
            && titles.contains(&format!("打开剪贴板历史{CLIPBOARD_SUFFIX}{UNAVAILABLE}"))
            && marked.len() == 3,
        "快捷键不可用时三项都应带后缀，实际 {titles:?}"
    );
    ensure!(
        e.app(|app| app.tray_tooltip())
            .ends_with("（快捷键不可用，详情见关于）"),
        "快捷键不可用时图标提示应追加说明"
    );
    e.app(|app| app.reload_hotkeys());
    for (role, label) in [
        (HotkeyRole::Shelf, "展开 / 收起挂载线"),
        (HotkeyRole::Latest, "打开最近访问文件"),
        (HotkeyRole::Clipboard, "打开剪贴板历史"),
    ] {
        ensure!(
            e.app(|app| app.hotkeys.is_registered(role)),
            "恢复后“{label}”快捷键应重新注册"
        );
    }
    let titles = e.app(|app| app.menu.titles());
    ensure!(
        !titles.iter().any(|t| t.contains(UNAVAILABLE)),
        "恢复后不应再有不可用后缀，实际 {titles:?}"
    );
    Ok(())
}

fn main_menu_structure(e: &E2e) -> E2eResult {
    let structure = e.app(|app| app.main_menu.structure());
    let want: Vec<(String, Vec<String>)> = vec![
        (
            "AgentAssistant".into(),
            ["关于 AgentAssistant", "设置…", "-", "退出 AgentAssistant"]
                .map(String::from)
                .to_vec(),
        ),
        (
            "编辑".into(),
            ["撤销", "剪切", "复制", "粘贴", "全选"]
                .map(String::from)
                .to_vec(),
        ),
        (
            "文件".into(),
            ["导入文件…", "关闭窗口"].map(String::from).to_vec(),
        ),
    ];
    ensure!(
        structure == want,
        "主菜单结构不符\n实际 {structure:?}\n期望 {want:?}"
    );
    let installed = NSApplication::sharedApplication(e.mtm).mainMenu().is_some();
    ensure!(installed, "应已安装为 NSApp 主菜单");
    Ok(())
}

fn about_text(e: &E2e) -> E2eResult {
    let _ = dialogs::take_recorded_info();
    let show = e
        .app(|app| app.menu.action_by_title("关于 AgentAssistant"))
        .ok_or("右键菜单应有“关于 AgentAssistant”")?;
    e.app(show);
    let shown = dialogs::take_recorded_info();
    ensure!(shown.len() == 1, "应显示一次关于，实际 {}", shown.len());
    let (title, body) = &shown[0];
    ensure!(
        title.starts_with("AgentAssistant（Rust 版）") && title.contains("（构建 "),
        "标题应带 Rust 版标识、版本与构建号，实际 {title:?}"
    );
    let (corner, shelf, latest, clip, days, recording, status, dir) = e.app(|app| {
        let s = app.assistant.settings();
        (
            s.trigger_corner.title().to_string(),
            s.shelf_shortcut.display(),
            s.latest_shortcut.display(),
            s.clipboard_shortcut.display(),
            s.clipboard_retention_days,
            s.records_clipboard,
            app.assistant.screenshot_status().to_string(),
            app.assistant.data_root().files_dir(),
        )
    });
    let record_text = if recording {
        format!("已开启，保留 {days} 天")
    } else {
        "已关闭".to_string()
    };
    for needle in [
        format!("鼠标移入屏幕{corner}展开吊栏。"),
        "停留时保持显示，离开后 3 秒收起。".to_string(),
        format!("展开 / 收起：{shelf} · 可用"),
        format!("打开最近文件：{latest} · 可用"),
        format!("剪贴板历史：{clip} · 可用（记录{record_text}）"),
        format!("截图监听：{status}"),
        format!("存储目录：{}", dir.display()),
    ] {
        ensure!(
            body.contains(&needle),
            "关于正文应含“{needle}”，实际：\n{body}"
        );
    }
    // 快捷键暂停（如设置窗口打开期间）：三项显示不可用。
    e.app(|app| app.hotkeys.suspend());
    e.app(show);
    let shown = dialogs::take_recorded_info();
    let body = &shown.first().ok_or("再次显示关于应有记录")?.1;
    ensure!(
        body.matches("不可用（设置中暂停，或已被占用）").count() == 3,
        "三个快捷键都应显示不可用，实际：\n{body}"
    );
    e.app(|app| app.reload_hotkeys());
    Ok(())
}

/// 经应用委托询问是否可退出（与 ⌘Q 同一路径）。必须在 `e.app` 闭包之外调用。
fn ask_terminate(e: &E2e) -> NSApplicationTerminateReply {
    let nsapp = NSApplication::sharedApplication(e.mtm);
    let delegate = nsapp.delegate().expect("应已登记应用委托");
    delegate.applicationShouldTerminate(&nsapp)
}

fn quit_protection_sleep_busy(e: &E2e) -> E2eResult {
    ensure!(
        ask_terminate(e) == NSApplicationTerminateReply::TerminateNow,
        "空闲且无未保存改动时应允许退出"
    );
    // 开始一次刷新任务但不收尾：核心处于“工作中”。
    let job = e
        .app(|app| app.assistant.begin_sleep_refresh())
        .ok_or("应能开始睡眠刷新任务")?;
    let _ = dialogs::take_recorded();
    ensure!(
        ask_terminate(e) == NSApplicationTerminateReply::TerminateCancel,
        "睡眠切换进行中应取消退出"
    );
    ensure!(
        dialogs::take_recorded().is_empty(),
        "睡眠切换中取消退出不提示"
    );
    let outcome = job.run();
    let _ = e.app(|app| app.assistant.finish_sleep(outcome));
    ensure!(
        ask_terminate(e) == NSApplicationTerminateReply::TerminateNow,
        "任务结束后应允许退出"
    );
    Ok(())
}

fn quit_protection_save_failure(e: &E2e) -> E2eResult {
    e.clear_files()?;
    e.seed_file("quit.txt", "原文")?;
    e.app(|app| editor::open_file(app, "quit.txt"));
    ensure!(
        e.wait_until(2.0, |app| app.editors.has_window("quit.txt")),
        "应打开 quit.txt 的编辑窗口"
    );
    let dir = e.root().files_dir();
    let set_mode = |mode| std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode));
    let result = save_failure_steps(e, &set_mode);
    let _ = set_mode(0o755);
    if let Some(window) = e.app(|app| app.editors.window("quit.txt")) {
        window.performClose(None);
        e.wait_until(2.0, |app| !app.editors.has_window("quit.txt"));
    }
    result
}

fn save_failure_steps(e: &E2e, set_mode: &dyn Fn(u32) -> std::io::Result<()>) -> E2eResult {
    set_mode(0o555).map_err(|err| err.to_string())?;
    let view = e
        .app(|app| app.editors.text_view("quit.txt"))
        .ok_or("quit.txt 应有文本窗口")?;
    view.setString(&objc2_foundation::NSString::from_str("改了但存不下"));
    view.didChangeText();
    let _ = dialogs::take_recorded();
    ensure!(
        ask_terminate(e) == NSApplicationTerminateReply::TerminateCancel,
        "编辑窗口保存失败时应取消退出"
    );
    ensure!(
        dialogs::take_recorded().contains(&"有文件保存失败，已取消退出。".to_string()),
        "应提示“有文件保存失败，已取消退出。”"
    );
    ensure!(
        e.app(|app| app.editors.has_window("quit.txt")),
        "取消退出后窗口应保留"
    );
    set_mode(0o755).map_err(|err| err.to_string())?;
    ensure!(
        ask_terminate(e) == NSApplicationTerminateReply::TerminateNow,
        "可写后应允许退出（并已保存）"
    );
    let saved = std::fs::read_to_string(e.root().files_dir().join("quit.txt"))
        .map_err(|err| err.to_string())?;
    ensure!(
        saved == "改了但存不下",
        "退出检查应强制保存，实际 {saved:?}"
    );
    Ok(())
}

fn window_lifecycle(e: &E2e) -> E2eResult {
    let nsapp = NSApplication::sharedApplication(e.mtm);
    let delegate = nsapp.delegate().expect("应已登记应用委托");
    ensure!(
        !delegate.applicationShouldTerminateAfterLastWindowClosed(&nsapp),
        "关闭最后一个窗口不应退出应用"
    );
    // Reopen：展开吊栏。
    e.app(actions::hide_shelf);
    ensure!(
        delegate.applicationShouldHandleReopen_hasVisibleWindows(&nsapp, false),
        "Reopen 应返回已处理"
    );
    ensure!(
        e.wait_until(1.0, |app| app.shelf.is_visible()),
        "Reopen 后吊栏应展开"
    );
    e.app(actions::hide_shelf);
    Ok(())
}

fn show_option(e: &E2e) -> E2eResult {
    app::apply_launch_options(&LaunchOptions::default());
    e.spin(0.2);
    ensure!(
        !e.app(|app| app.shelf.is_visible()),
        "没有 --show 时启动不应展开吊栏"
    );
    app::apply_launch_options(&LaunchOptions {
        show: true,
        ..Default::default()
    });
    ensure!(
        e.wait_until(1.0, |app| app.shelf.is_visible()),
        "--show 应让吊栏展开"
    );
    e.app(actions::hide_shelf);
    Ok(())
}

/// App 正被占用（重入）时询问退出：不得直接放行（审查 M3）。保存失败时，借用释放后的重试结果必须是取消。
fn busy_borrow_terminate(e: &E2e) -> E2eResult {
    e.clear_files()?;
    e.seed_file("busy.txt", "原文")?;
    e.app(|app| editor::open_file(app, "busy.txt"));
    ensure!(
        e.wait_until(2.0, |app| app.editors.has_window("busy.txt")),
        "应打开 busy.txt 的编辑窗口"
    );
    let dir = e.root().files_dir();
    let set_mode = |mode| std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode));
    let result = busy_borrow_terminate_steps(e, &set_mode);
    let _ = set_mode(0o755);
    if let Some(window) = e.app(|app| app.editors.window("busy.txt")) {
        window.performClose(None);
        e.wait_until(2.0, |app| !app.editors.has_window("busy.txt"));
    }
    result
}

fn busy_borrow_terminate_steps(
    e: &E2e,
    set_mode: &dyn Fn(u32) -> std::io::Result<()>,
) -> E2eResult {
    set_mode(0o555).map_err(|err| err.to_string())?;
    let view = e
        .app(|app| app.editors.text_view("busy.txt"))
        .ok_or("busy.txt 应有文本窗口")?;
    view.setString(&objc2_foundation::NSString::from_str("改了但存不下"));
    view.didChangeText();
    let _ = dialogs::take_recorded();

    // 借用被占用时询问：不能直接放行（否则未保存的改动会随退出丢失）。
    let reply = e.app(|_| ask_terminate(e));
    ensure!(
        reply != NSApplicationTerminateReply::TerminateNow,
        "App 被占用时不应直接允许退出，实际 {reply:?}"
    );
    // 借用释放后按正常保护逻辑重检：保存失败 → 取消并提示（此处不 spin，免得延后任务抢先答复系统）。
    ensure!(
        add_files::retry_pending_terminate() == Some(false),
        "借用释放后重检：保存失败应取消退出"
    );
    ensure!(
        dialogs::take_recorded().contains(&"有文件保存失败，已取消退出。".to_string()),
        "应提示“有文件保存失败，已取消退出。”"
    );
    ensure!(
        e.app(|app| app.editors.has_window("busy.txt")),
        "取消退出后窗口应保留"
    );
    // 可写后再次在被占用时询问：重检通过（并已保存）。
    set_mode(0o755).map_err(|err| err.to_string())?;
    let reply = e.app(|_| ask_terminate(e));
    ensure!(
        reply == NSApplicationTerminateReply::TerminateLater,
        "App 被占用时应答复 TerminateLater，实际 {reply:?}"
    );
    ensure!(
        add_files::retry_pending_terminate() == Some(true),
        "借用释放后重检：可写时应允许退出"
    );
    ensure!(
        add_files::retry_pending_terminate().is_none(),
        "结论给出后不应再有待决询问"
    );
    let saved = std::fs::read_to_string(e.root().files_dir().join("busy.txt"))
        .map_err(|err| err.to_string())?;
    ensure!(saved == "改了但存不下", "重检应强制保存，实际 {saved:?}");
    Ok(())
}

/// App 正被占用（重入）时关闭编辑窗口：不得直接放行（审查 M3），随后在借用释放后按正常保护逻辑重试。
fn busy_borrow_close(e: &E2e) -> E2eResult {
    e.clear_files()?;
    e.seed_file("busy-close.txt", "原文")?;
    e.app(|app| editor::open_file(app, "busy-close.txt"));
    ensure!(
        e.wait_until(2.0, |app| app.editors.has_window("busy-close.txt")),
        "应打开 busy-close.txt 的编辑窗口"
    );
    let window = e
        .app(|app| app.editors.window("busy-close.txt"))
        .ok_or("应有窗口")?;
    let delegate = window.delegate().ok_or("编辑窗口应有代理")?;
    let allowed = e.app(|_| delegate.windowShouldClose(&window));
    ensure!(!allowed, "App 被占用时关闭窗口不应直接放行");
    ensure!(
        e.wait_until(2.0, |app| !app.editors.has_window("busy-close.txt")),
        "借用释放后应按正常保护逻辑重试并关闭窗口"
    );

    // 保存失败时：被占用时拦下，借用释放后重试仍被保护逻辑拦下（窗口保留并提示）。
    e.seed_file("busy-close2.txt", "原文")?;
    e.app(|app| editor::open_file(app, "busy-close2.txt"));
    ensure!(
        e.wait_until(2.0, |app| app.editors.has_window("busy-close2.txt")),
        "应打开 busy-close2.txt 的编辑窗口"
    );
    let dir = e.root().files_dir();
    let set_mode = |mode| std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode));
    let result = busy_close_save_failure(e, &set_mode);
    let _ = set_mode(0o755);
    if let Some(window) = e.app(|app| app.editors.window("busy-close2.txt")) {
        window.performClose(None);
        e.wait_until(2.0, |app| !app.editors.has_window("busy-close2.txt"));
    }
    result
}

/// 经右键菜单“退出 AgentAssistant”的真实菜单项动作退出时（审查 N1 修复后退出改在借用之外请求），
/// 退出保护照常生效：睡眠切换中静默取消；编辑窗口保存失败时提示并取消、窗口保留。
/// 取消后进程继续运行——若误放行，进程会真实退出，整套 e2e 打印不出 PASS，验收判失败。
fn menu_quit_protection(e: &E2e) -> E2eResult {
    let job = e
        .app(|app| app.assistant.begin_sleep_refresh())
        .ok_or("应能开始睡眠刷新任务")?;
    let _ = dialogs::take_recorded();
    super::quit::click_quit_item(e)?;
    e.spin(0.5);
    ensure!(
        dialogs::take_recorded().is_empty(),
        "睡眠切换中经菜单退出应静默取消（不提示）"
    );
    let outcome = job.run();
    let _ = e.app(|app| app.assistant.finish_sleep(outcome));

    e.clear_files()?;
    e.seed_file("menu-quit.txt", "原文")?;
    e.app(|app| editor::open_file(app, "menu-quit.txt"));
    ensure!(
        e.wait_until(2.0, |app| app.editors.has_window("menu-quit.txt")),
        "应打开 menu-quit.txt 的编辑窗口"
    );
    let dir = e.root().files_dir();
    let set_mode = |mode| std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode));
    let result = menu_quit_save_failure(e, &set_mode);
    let _ = set_mode(0o755);
    if let Some(window) = e.app(|app| app.editors.window("menu-quit.txt")) {
        window.performClose(None);
        e.wait_until(2.0, |app| !app.editors.has_window("menu-quit.txt"));
    }
    result
}

fn menu_quit_save_failure(e: &E2e, set_mode: &dyn Fn(u32) -> std::io::Result<()>) -> E2eResult {
    set_mode(0o555).map_err(|err| err.to_string())?;
    let view = e
        .app(|app| app.editors.text_view("menu-quit.txt"))
        .ok_or("menu-quit.txt 应有文本窗口")?;
    view.setString(&objc2_foundation::NSString::from_str("改了但存不下"));
    view.didChangeText();
    let _ = dialogs::take_recorded();
    super::quit::click_quit_item(e)?;
    e.spin(0.5);
    ensure!(
        dialogs::take_recorded().contains(&"有文件保存失败，已取消退出。".to_string()),
        "经菜单退出且保存失败时应提示“有文件保存失败，已取消退出。”"
    );
    ensure!(
        e.app(|app| app.editors.has_window("menu-quit.txt")),
        "经菜单退出被取消后窗口应保留"
    );
    Ok(())
}

fn busy_close_save_failure(e: &E2e, set_mode: &dyn Fn(u32) -> std::io::Result<()>) -> E2eResult {
    set_mode(0o555).map_err(|err| err.to_string())?;
    let view = e
        .app(|app| app.editors.text_view("busy-close2.txt"))
        .ok_or("应有文本窗口")?;
    view.setString(&objc2_foundation::NSString::from_str("改了但存不下"));
    view.didChangeText();
    let _ = dialogs::take_recorded();
    let window = e
        .app(|app| app.editors.window("busy-close2.txt"))
        .ok_or("应有窗口")?;
    let delegate = window.delegate().ok_or("编辑窗口应有代理")?;
    ensure!(
        !e.app(|_| delegate.windowShouldClose(&window)),
        "App 被占用时关闭窗口不应直接放行"
    );
    e.spin(0.4);
    ensure!(
        e.app(|app| app.editors.has_window("busy-close2.txt")),
        "借用释放后重试：保存失败时窗口应保留"
    );
    ensure!(
        dialogs::take_recorded().contains(
            &"文件尚未保存，窗口将保留。请检查存储目录和可用空间，然后重试。".to_string()
        ),
        "借用释放后重试应走正常保护逻辑并提示"
    );
    Ok(())
}
