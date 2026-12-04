//! e2e 场景·设置窗口（任务单 08）：窗口结构、快捷键录入（构造按键事件交给录入器，不合成系统级事件）、
//! 录入中不可保存、重复快捷键被拒且窗口仍可见、改触发角并保存后吊栏位置随之改变、
//! 取消/恢复默认、关闭后全局快捷键恢复。
//!
//! 点击按钮必须在 `e.app` 闭包外（按钮目标经 `with_app` 进入，闭包内会重入）。
//! 快捷键试注册用假实现（见 `ports::e2e_ports`），实际注册的仍是 e2e 的测试按键；设置只写隔离数据根。

use agentassistant_core::settings::{KeyboardShortcut, MOD_COMMAND, MOD_CONTROL};
use agentassistant_core::shelf_policy::TriggerCorner;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSButton, NSControlStateValueOff, NSControlStateValueOn, NSEvent, NSEventModifierFlags,
    NSEventType, NSPopUpButton, NSView,
};
use objc2_foundation::{NSPoint, NSString};

use super::{ensure, E2e, E2eResult};
use crate::app::actions;
use crate::hotkeys::HotkeyRole;
use crate::settings_window::{Controls, ShortcutRecorder};

/// 递归收集全部子视图。
fn descendants(view: &NSView) -> Vec<Retained<NSView>> {
    let mut out = Vec::new();
    for sub in view.subviews().iter() {
        out.extend(descendants(&sub));
        out.push(sub);
    }
    out
}

/// 构造一个按键事件对象（只是对象，不进入系统事件队列）。
fn key_event(
    window_number: isize,
    flags: NSEventModifierFlags,
    chars: &str,
    code: u16,
) -> Retained<NSEvent> {
    NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
        NSEventType::KeyDown,
        NSPoint::ZERO,
        flags,
        0.0,
        window_number,
        None,
        &NSString::from_str(chars),
        &NSString::from_str(chars),
        false,
        code,
    )
    .expect("无法构造按键事件")
}

fn controls(e: &E2e) -> Result<Controls, String> {
    e.app(|app| app.settings_window.controls())
        .ok_or_else(|| "设置窗口应已打开".to_string())
}

pub(super) fn open_window(e: &E2e) -> Result<Controls, String> {
    let open = e
        .app(|app| app.menu.action_by_title("设置…"))
        .ok_or("右键菜单应有“设置…”")?;
    e.app(open);
    controls(e)
}

pub(super) fn window_visible(e: &E2e) -> bool {
    e.app(|app| app.settings_window.window().is_some_and(|w| w.isVisible()))
}

/// 点击按钮（与鼠标点击同样走目标-动作）。
pub(super) fn click(button: &NSButton) {
    // SAFETY: 按钮的目标实现了对应动作，sender 传 nil 合法。
    unsafe { button.performClick(None) };
}

pub fn run(e: &mut E2e) -> E2eResult {
    e.app(|app| app.assistant.set_trigger_corner(TriggerCorner::TopLeft));
    e.app(|app| app.shelf.hide());
    ensure!(
        !e.root().settings_file().exists(),
        "场景开始时不应已有 settings.json"
    );

    // —— 打开：结构 ——
    let c = open_window(e)?;
    ensure!(window_visible(e), "点“设置…”后窗口应可见");
    let window = e.app(|app| app.settings_window.window()).unwrap();
    ensure!(
        window.title().to_string() == "AgentAssistant 设置",
        "窗口标题不对：{}",
        window.title()
    );
    let content = window.contentView().unwrap();
    let size = content.frame().size;
    ensure!(
        (size.width, size.height) == (520.0, 420.0),
        "窗口内容应为 520×420，实际 {size:?}"
    );
    let views = descendants(&content);
    let recorders = views
        .iter()
        .filter(|v| v.downcast_ref::<ShortcutRecorder>().is_some())
        .count();
    ensure!(recorders == 3, "应有 3 个快捷键录入器，实际 {recorders}");
    let popups: Vec<&NSPopUpButton> = views
        .iter()
        .filter_map(|v| v.downcast_ref::<NSPopUpButton>())
        .collect();
    ensure!(
        popups.len() == 2,
        "应有触发角与保留天数两个下拉，实际 {}",
        popups.len()
    );
    let corner_titles: Vec<String> = c
        .corner
        .itemTitles()
        .iter()
        .map(|t| t.to_string())
        .collect();
    ensure!(
        corner_titles == ["左上角", "右上角", "左下角", "右下角"],
        "触发角下拉选项不对：{corner_titles:?}"
    );
    let button_titles: Vec<String> = views
        .iter()
        .filter_map(|v| v.downcast_ref::<NSButton>())
        .filter(|b| b.downcast_ref::<ShortcutRecorder>().is_none())
        .map(|b| b.title().to_string())
        .collect();
    for title in ["恢复默认", "取消", "保存"] {
        ensure!(
            button_titles.iter().any(|t| t == title),
            "缺少按钮“{title}”：{button_titles:?}"
        );
    }
    ensure!(
        c.save.keyEquivalent().to_string() == "\r",
        "保存按钮应响应回车"
    );
    let retention_titles: Vec<String> = c
        .retention
        .itemTitles()
        .iter()
        .map(|t| t.to_string())
        .collect();
    ensure!(
        retention_titles == ["1 天", "2 天", "3 天", "5 天", "7 天", "14 天", "30 天"],
        "保留天数选项不对：{retention_titles:?}"
    );
    // 初始值取自当前设置。
    ensure!(
        c.recorders[0].shortcut().display() == "⌃⌥Space",
        "展开/收起初始值不对"
    );
    ensure!(
        c.recorders[1].shortcut().display() == "⌃⌥Return",
        "最近文件初始值不对"
    );
    ensure!(
        c.recorders[2].shortcut().display() == "⌃⌥V",
        "剪贴板初始值不对"
    );
    ensure!(c.corner.indexOfSelectedItem() == 0, "触发角初始应为左上角");
    ensure!(c.retention.selectedTag() == 3, "保留天数初始应为 3 天");
    ensure!(
        c.records.state() == NSControlStateValueOn,
        "记录复选框初始应勾选"
    );
    // 打开期间全局快捷键暂停。
    ensure!(
        !e.app(|app| app.hotkeys.is_registered(HotkeyRole::Shelf)),
        "设置窗口打开期间全局快捷键应暂停"
    );

    // —— 录入 ⌃⌘J：点击进入录入，再收到按键事件 ——
    let window_number = window.windowNumber();
    click(&c.recorders[1]);
    ensure!(c.recorders[1].is_recording(), "点击后应进入录入状态");
    ensure!(
        c.recorders[1].title().to_string() == "请按快捷键…",
        "录入时标题应为提示"
    );
    let event = key_event(
        window_number,
        NSEventModifierFlags::Control | NSEventModifierFlags::Command,
        "j",
        38,
    );
    ensure!(
        c.recorders[1].performKeyEquivalent(&event),
        "录入器应消费按键"
    );
    let recorded = c.recorders[1].shortcut();
    ensure!(
        recorded
            == KeyboardShortcut {
                key_code: 38,
                modifiers: MOD_CONTROL | MOD_COMMAND,
                key_label: "J".into()
            },
        "录入结果不对：{recorded:?}"
    );
    ensure!(!c.recorders[1].is_recording(), "录入完成后应退出录入状态");
    ensure!(
        c.recorders[1].title().to_string() == "⌃⌘J",
        "录入完成后标题应显示快捷键"
    );

    // —— Esc 取消录入；录入中不可保存 ——
    click(&c.recorders[2]);
    click(&c.save);
    ensure!(
        c.message.stringValue().to_string() == "请先完成快捷键录入，或按 Esc 取消录入。",
        "录入中保存应提示先完成录入：{}",
        c.message.stringValue()
    );
    ensure!(
        window_visible(e) && !e.root().settings_file().exists(),
        "录入中保存应被拒绝且不写盘"
    );
    let esc = key_event(window_number, NSEventModifierFlags::empty(), "\u{1b}", 53);
    ensure!(
        c.recorders[2].performKeyEquivalent(&esc),
        "录入器应消费 Esc"
    );
    ensure!(
        !c.recorders[2].is_recording() && c.recorders[2].shortcut().display() == "⌃⌥V",
        "Esc 应取消录入并保持原值"
    );
    ensure!(
        c.recorders[2].title().to_string() == "⌃⌥V",
        "取消录入后标题应还原"
    );

    // —— 同一时刻只有一个录入器在录入；失去第一响应者即结束录入 ——
    click(&c.recorders[0]);
    click(&c.recorders[1]);
    ensure!(
        !c.recorders[0].is_recording() && c.recorders[1].is_recording(),
        "开始录入另一个录入器时，上一个应结束录入"
    );
    ensure!(
        c.recorders[0].title().to_string() == c.recorders[0].shortcut().display(),
        "被结束录入的录入器应还原标题"
    );
    window.makeFirstResponder(None);
    ensure!(
        !c.recorders.iter().any(|r| r.is_recording()),
        "失去第一响应者后不应仍处于录入状态"
    );

    // —— 重复快捷键：保存被拒，窗口仍可见 ——
    c.recorders[0].set_shortcut(c.recorders[1].shortcut());
    // 录入标志残留、却不是第一响应者（状态与焦点不一致）：保存前应先清理，而不是误报“录入中”
    window.makeFirstResponder(None);
    c.recorders[2].force_recording_flag_for_e2e();
    click(&c.save);
    ensure!(window_visible(e), "快捷键重复时窗口应保持可见");
    ensure!(
        c.message.stringValue().to_string() == "不同功能不能使用相同的快捷键。",
        "重复快捷键应在窗口内提示：{}",
        c.message.stringValue()
    );
    ensure!(!e.root().settings_file().exists(), "被拒绝的设置不应写盘");
    ensure!(
        e.app(|app| app.assistant.settings().latest_shortcut.display()) == "⌃⌥Return",
        "被拒绝的设置不应生效"
    );

    // —— 改为右下角并保存 ——
    let top_frame = {
        e.app(actions::show_shelf);
        let frame = e.app(|app| app.shelf.panel_frame());
        e.app(|app| app.shelf.hide());
        frame
    };
    c.recorders[0].set_shortcut(KeyboardShortcut::shelf());
    c.corner.selectItemAtIndex(3);
    click(&c.save);
    ensure!(
        !window_visible(e),
        "保存成功后窗口应关闭，提示：{}",
        c.message.stringValue()
    );
    ensure!(
        !e.app(|app| app.settings_window.is_open()),
        "保存成功后设置窗口状态应清空"
    );
    let saved = e.app(|app| app.assistant.settings().clone());
    ensure!(
        saved.trigger_corner == TriggerCorner::BottomRight,
        "触发角应为右下角"
    );
    ensure!(
        saved.latest_shortcut == recorded,
        "最近文件快捷键应为录入值"
    );
    ensure!(
        e.app(|app| app.assistant.trigger_corner()) == TriggerCorner::BottomRight,
        "触发角应立即生效"
    );
    let text = std::fs::read_to_string(e.root().settings_file())
        .map_err(|err| format!("settings.json 应已写出：{err}"))?;
    ensure!(
        text.contains("\"triggerCorner\":\"bottomRight\"") && text.contains("\"keyLabel\":\"J\""),
        "settings.json 内容不对：{text}"
    );
    ensure!(
        e.app(|app| app.hotkeys.is_registered(HotkeyRole::Shelf)),
        "关闭设置窗口后全局快捷键应恢复"
    );
    e.app(actions::show_shelf);
    let bottom_frame = e.app(|app| app.shelf.panel_frame());
    let expected = e.app(|app| {
        app.assistant
            .shelf_frame(crate::shelf::visible_frame(app.mtm))
    });
    ensure!(
        bottom_frame == expected,
        "吊栏应按新触发角摆放：{bottom_frame:?} 期望 {expected:?}"
    );
    ensure!(
        bottom_frame.y.total_cmp(&top_frame.y).is_lt(),
        "右下角的吊栏应在屏幕下缘：上 {top_frame:?} 下 {bottom_frame:?}"
    );
    e.app(|app| app.shelf.hide());

    // —— 重新打开：显示已保存的值；改保留天数与记录开关 ——
    let c = open_window(e)?;
    ensure!(
        c.recorders[1].shortcut() == recorded,
        "重新打开应显示已保存的快捷键"
    );
    ensure!(c.corner.indexOfSelectedItem() == 3, "重新打开应选中右下角");
    c.retention.selectItemWithTag(7);
    c.records.setState(NSControlStateValueOff);
    click(&c.save);
    ensure!(
        !window_visible(e),
        "保存后窗口应关闭，提示：{}",
        c.message.stringValue()
    );
    ensure!(
        e.app(|app| app.assistant.clipboard_retention_days()) == 7,
        "保留天数应立即生效"
    );
    ensure!(
        !e.app(|app| app.assistant.records_clipboard()),
        "记录开关应立即生效"
    );

    // —— 取消：不保存 ——
    let c = open_window(e)?;
    c.corner.selectItemAtIndex(0);
    click(&c.cancel);
    ensure!(!window_visible(e), "取消应关闭窗口");
    ensure!(
        e.app(|app| app.assistant.trigger_corner()) == TriggerCorner::BottomRight,
        "取消不应改变设置"
    );
    ensure!(
        e.app(|app| app.hotkeys.is_registered(HotkeyRole::Latest)),
        "取消关闭后全局快捷键应恢复"
    );

    // —— 恢复默认并保存，场景结束时回到默认设置 ——
    let c = open_window(e)?;
    click(&c.reset);
    ensure!(
        c.recorders[1].shortcut().display() == "⌃⌥Return",
        "恢复默认应还原快捷键"
    );
    ensure!(c.corner.indexOfSelectedItem() == 0, "恢复默认应选中左上角");
    ensure!(c.retention.selectedTag() == 3, "恢复默认应选中 3 天");
    ensure!(
        c.records.state() == NSControlStateValueOn,
        "恢复默认应勾选记录"
    );
    click(&c.save);
    ensure!(
        !window_visible(e),
        "保存后窗口应关闭，提示：{}",
        c.message.stringValue()
    );
    ensure!(
        e.app(|app| app.assistant.settings().clone())
            == agentassistant_core::settings::AppSettings::default(),
        "恢复默认并保存后应为默认设置"
    );
    ensure!(
        e.app(|app| app.assistant.trigger_corner()) == TriggerCorner::TopLeft,
        "触发角应回到左上角"
    );
    Ok(())
}
