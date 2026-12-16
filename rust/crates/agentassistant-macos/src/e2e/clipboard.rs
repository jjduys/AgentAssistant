//! e2e 场景·剪贴板历史（任务单 07）：不碰通用剪贴板——快照直接注入，轮询用独立的命名剪贴板。
//! 覆盖：快捷键注册与菜单项、注入快照后吊栏出现橙色卡片、快捷键动作打开文件窗口、
//! 编辑窗口热重载、命名剪贴板轮询（含隐藏类型被忽略）、移出卡片清空记录。
//! 真实按 ⌃⌥V、真实在其他应用里复制列入人工清单。

use agentassistant_core::assistant::ClipboardSnapshot;
use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
use objc2_foundation::NSString;

use super::{ensure, E2e, E2eResult};
use crate::app::actions;
use crate::clipboard_monitor;
use crate::editor;

const NAME: &str = "剪贴板历史.md";

pub fn run(e: &mut E2e) -> E2eResult {
    let result = scenarios(e);
    cleanup(e);
    result
}

fn snapshot(count: i64, text: &str) -> ClipboardSnapshot {
    ClipboardSnapshot {
        change_count: count,
        types: vec!["public.utf8-plain-text".into()],
        text: Some(text.to_string()),
        source_bundle_id: Some("com.apple.Notes".into()),
        source_path: None,
    }
}

fn submit(e: &E2e, snap: ClipboardSnapshot) {
    e.app(|app| clipboard_monitor::submit_snapshot(app, &snap));
}

fn disk(e: &E2e) -> String {
    std::fs::read_to_string(e.root().files_dir().join(NAME)).unwrap_or_default()
}

fn scenarios(e: &mut E2e) -> E2eResult {
    e.clear_files()?;
    let titles = e.app(|app| app.menu.titles());
    ensure!(
        titles
            .iter()
            .any(|t| t.starts_with("打开剪贴板历史（") && t.ends_with('）')),
        "菜单应含“打开剪贴板历史（<快捷键>）”，实际 {titles:?}"
    );

    // 收起吊栏，使用独立系统剪贴板，完全由事件泵发现复制。
    e.app(actions::hide_shelf);
    let pb = NSPasteboard::pasteboardWithUniqueName();
    let copy = |text: &str| {
        pb.clearContents();
        pb.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString });
    };
    copy("启动前就有");
    e.app(|app| app.clipboard.use_pasteboard(Some(pb.clone())));
    e.spin(0.3);
    ensure!(
        !e.root().files_dir().join(NAME).exists(),
        "基线不应生成文件"
    );
    copy("第一条 剪贴板文字");
    ensure!(
        e.wait_until(2.0, |_| disk(e).contains("第一条 剪贴板文字")),
        "首次复制应自动建文件"
    );
    let first = disk(e);
    ensure!(!first.contains("启动前就有"), "启动时已有内容不记录");
    copy("后台第二条");
    ensure!(
        e.wait_until(2.0, |_| disk(e).contains("后台第二条")),
        "再次复制应自动更新"
    );
    let updated = disk(e);
    ensure!(
        updated
            .split_once("后台第二条")
            .is_some_and(|(_, rest)| rest.contains("第一条 剪贴板文字")),
        "最新复制的内容应在旧内容上方"
    );
    ensure!(!e.app(|app| app.shelf.is_visible()), "复制不应展开吊栏");
    e.app(|app| app.clipboard.use_pasteboard(None));
    e.app(actions::show_shelf);
    ensure!(
        e.wait_until(1.0, |app| app.shelf.is_visible()),
        "吊栏应展开"
    );
    let orange = e.app(|app| {
        app.shelf
            .cards()
            .iter()
            .any(|c| c.title() == NAME && c.border_is_orange() && c.has_badge())
    });
    ensure!(orange, "吊栏应出现橙色样式的剪贴板历史卡片");
    e.app(actions::hide_shelf);

    // 快捷键动作打开文件窗口；再复制后窗口热重载。
    e.app(clipboard_monitor::open_history);
    ensure!(
        e.wait_until(2.0, |app| app.editors.has_window(NAME)),
        "打开剪贴板历史后应出现文件窗口"
    );
    submit(e, snapshot(1_000_003, "第二条 热重载"));
    ensure!(
        e.wait_until(3.0, |app| app
            .editors
            .text_of(NAME)
            .is_some_and(|t| t.contains("第二条 热重载"))),
        "编辑窗口应热重载出新内容"
    );

    // 命名剪贴板轮询：普通文字被记录，隐藏类型被忽略。
    let pb = NSPasteboard::pasteboardWithUniqueName();
    pb.clearContents();
    e.app(|app| app.clipboard.use_pasteboard(Some(pb.clone())));
    e.spin(0.7); // 先让监视器取到基线
    pb.clearContents();
    pb.setString_forType(&NSString::from_str("来自命名剪贴板"), unsafe {
        NSPasteboardTypeString
    });
    ensure!(
        e.wait_until(3.0, |app| app
            .assistant
            .clipboard_entries()
            .iter()
            .any(|x| x.text == "来自命名剪贴板")),
        "轮询应记录命名剪贴板里的文字"
    );
    let before = e.app(|app| app.assistant.clipboard_entries().len());
    pb.clearContents();
    let concealed = NSString::from_str("org.nspasteboard.ConcealedType");
    // SAFETY: 声明的类型是字符串常量，owner 为空时由随后的 setString 直接提供数据。
    unsafe {
        pb.declareTypes_owner(
            &objc2_foundation::NSArray::from_retained_slice(&[
                NSString::from_str("public.utf8-plain-text"),
                concealed,
            ]),
            None,
        )
    };
    pb.setString_forType(&NSString::from_str("机密"), unsafe {
        NSPasteboardTypeString
    });
    e.spin(1.2);
    ensure!(
        e.app(|app| app.assistant.clipboard_entries().len()) == before,
        "隐藏类型不应被记录"
    );
    e.app(|app| app.clipboard.use_pasteboard(None));

    // 移出卡片：窗口关闭、文件消失、隐藏记录清空，之后再复制重新生成。
    e.app(|app| editor::remove_file(app, NAME));
    ensure!(
        e.app(|app| app.assistant.clipboard_entries().is_empty()),
        "移出后隐藏记录应清空"
    );
    ensure!(
        !e.root().files_dir().join(NAME).exists()
            && !e
                .root()
                .files_dir()
                .join(".clipboard-history.json")
                .exists(),
        "移出后文件与隐藏记录都应消失"
    );
    submit(e, snapshot(1_000_004, "重新开始"));
    ensure!(
        disk(e).contains("重新开始") && !disk(e).contains("第一条"),
        "清空后再复制应只含新内容"
    );
    Ok(())
}

fn cleanup(e: &E2e) {
    e.app(|app| app.clipboard.use_pasteboard(None));
    if let Some(window) = e.app(|app| app.editors.window(NAME)) {
        window.performClose(None);
        e.wait_until(2.0, |app| !app.editors.has_window(NAME));
    }
    e.app(actions::hide_shelf);
    let _ = e.clear_files();
    super::open_edit::settle_inactive(e);
}
