//! e2e 场景·⌃⌥Return 打开吊栏默认展示的全部文件（任务单 16，用户故事 85–86）。
//!
//! 触发：经 e2e 专用触发入口 [`hotkeys::trigger_for_e2e`] 执行与 ⌃⌥Return 按下时相同的处理函数
//! （不注册真实 ⌃⌥Return，e2e 只注册 ⌃⌥⌘F17–F19）。断言读取真实 NSWindow 标签组与 `.access-history.json`。
//! 与单击卡片共用同一套批量打开逻辑，任务单 15 的两项修正在这条路径上同样断言：
//! 按键处理时快照（其后吊栏数据变化不影响集合）、只有用户选中标签才记访问（后台 + 卡顿时系统置 key 不记）。

use agentassistant_core::shelf_policy::{Point, Rect, TriggerCorner};
use agentassistant_core::store::CLIPBOARD_HISTORY_FILE_NAME;

use super::open_edit::settle_inactive;
use super::single_click::{
    access_stamps, changed, close_all, expand_shelf, only_user_selection_records_access, prepare,
    scroll_to_oldest, selected_name, shelf_changes, tab_names,
};
use super::{ensure, E2e, E2eResult};
use crate::app::actions;
use crate::dialogs;
use crate::hotkeys::{self, HotkeyRole};

/// 吊栏默认展示的最新 7 张（9 张卡片时）。
const NEWEST_SEVEN: [&str; 7] = [
    "f3.md", "f4.md", "f5.md", "f6.md", "f7.md", "f8.md", "f9.md",
];

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

pub fn run(e: &mut E2e) -> E2eResult {
    let result = scenarios(e);
    close_all(e);
    let _ = close(e, CLIPBOARD_HISTORY_FILE_NAME);
    e.app(actions::hide_shelf);
    e.resume_clock();
    let _ = e.clear_files();
    settle_inactive(e);
    result
}

/// 按一次 ⌃⌥Return（e2e 触发入口，走热键的同一个处理函数）。
fn press_latest(e: &E2e) {
    e.app(|app| hotkeys::trigger_for_e2e(app, HotkeyRole::Latest));
}

fn close(e: &E2e, name: &str) -> E2eResult {
    if let Some(window) = e.app(|app| app.editors.window(name)) {
        window.performClose(None);
        ensure!(
            e.wait_until(2.0, |app| !app.editors.has_window(name)),
            "关闭 {name} 的窗口后应从表中移除"
        );
    }
    Ok(())
}

/// 不关窗口，把访问顺序重排为给定顺序（受控时钟每次推进 1 秒），并刷新吊栏。
fn reorder(e: &E2e, order: &[String]) -> E2eResult {
    for name in order {
        e.advance_clock(1.0);
        e.app(|app| app.assistant.touch_file(name))
            .map_err(|err| format!("记访问 {name} 失败：{err}"))?;
    }
    e.app(crate::editor::refresh_shelf);
    Ok(())
}

fn scenarios(e: &mut E2e) -> E2eResult {
    let nine = names(&[
        "f1.md", "f2.md", "f3.md", "f4.md", "f5.md", "f6.md", "f7.md", "f8.md", "f9.md",
    ]);
    let seven = names(&NEWEST_SEVEN);
    let mut known = nine.clone();
    known.push("f10.md".into());

    // ① 吊栏收起、应用在后台、没有已开窗口：按下后（执行前）吊栏数据变化，打开集合仍是按键那一刻
    //    默认展示的 7 张；顺序与吊栏一致、选中最新、只有最新记访问。
    prepare(e, &nine)?;
    ensure!(!e.app(|app| app.shelf.is_visible()), "测试前提：吊栏应收起");
    press_latest(e);
    shelf_changes(e, "f10.md")?;
    let before = access_stamps(e);
    ensure!(
        e.wait_until(2.0, |app| app.editors.window_count() >= seven.len()),
        "⌃⌥Return 后应打开默认展示的 7 张 {seven:?}，实际窗口数 {}",
        e.app(|app| app.editors.window_count())
    );
    e.spin(0.5);
    ensure!(
        tab_names(e, &known) == seven,
        "标签组成员与顺序应为按键那一刻默认展示的 {seven:?}（其后新加入的 f10.md 不算），实际 {:?}",
        tab_names(e, &known)
    );
    ensure!(
        selected_name(e, &known).as_deref() == Some("f9.md"),
        "选中的标签应是最新的 f9.md，实际 {:?}",
        selected_name(e, &known)
    );
    ensure!(
        changed(&before, &access_stamps(e)) == names(&["f9.md"]),
        "只有最新的 f9.md 应记访问，实际变化 {:?}",
        changed(&before, &access_stamps(e))
    );
    if e.screen_locked() {
        e.unverified(
            "⌃⌥Return：最新文件成为 key 窗口",
            "屏幕已锁定，窗口无法成为 key",
        );
    } else {
        let window = e.app(|app| app.editors.window("f9.md")).unwrap();
        ensure!(
            e.wait_until(1.5, |_| window.isKeyWindow()),
            "最新的 f9.md 应成为 key 窗口"
        );
    }
    only_user_selection_records_access(e, &seven, "f9.md", &known)?;

    // ② 吊栏展开并翻到最旧一端：打开集合仍是默认展示的最新 7 张，与当前滚动位置无关。
    close_all(e);
    prepare(e, &nine)?;
    expand_shelf(e)?;
    scroll_to_oldest(e)?;
    let seen = e.app(|app| app.shelf.visible_card_titles());
    ensure!(
        seen.contains(&"f1.md".to_string()),
        "测试前提：翻到最旧一端应看到 f1.md，实际 {seen:?}"
    );
    press_latest(e);
    ensure!(
        e.wait_until(2.0, |app| app.editors.window_count() >= seven.len()),
        "吊栏滚到较早位置时 ⌃⌥Return 也应打开默认展示的 7 张，实际窗口数 {}",
        e.app(|app| app.editors.window_count())
    );
    e.spin(0.5);
    ensure!(
        tab_names(e, &known) == seven,
        "吊栏滚到较早位置时打开集合应为 {seven:?}，实际 {:?}",
        tab_names(e, &known)
    );

    // ③ 已开着 f5.md：不重复、位置不变，缺的按吊栏顺序追加到末尾。
    close_all(e);
    prepare(e, &nine)?;
    e.app(|app| crate::editor::open_file(app, "f5.md"));
    ensure!(
        e.wait_until(1.5, |app| app.editors.has_window("f5.md")),
        "预先打开 f5.md 失败"
    );
    // 等这次明确打开引起的激活与 key 通知送达（解锁环境下它会稍后到达并记 f5 的访问），再布置访问顺序，
    // 避免它落在下面“按键前后”的对比区间里。
    let f5 = e.app(|app| app.editors.window("f5.md")).unwrap();
    if !e.screen_locked() {
        e.wait_until(1.5, |_| f5.isKeyWindow());
    }
    e.spin(0.5);
    reorder(e, &nine)?;
    // 受控时钟冻结：再推进 1 秒，使这次打开记下的访问时间与 reorder 里的不同。
    e.advance_clock(1.0);
    settle_inactive(e);
    let before = access_stamps(e);
    press_latest(e);
    ensure!(
        e.wait_until(2.0, |app| app.editors.window_count() >= seven.len()),
        "已开 f5.md 时应补开其余 6 张，实际窗口数 {}",
        e.app(|app| app.editors.window_count())
    );
    e.spin(0.5);
    let expected = names(&[
        "f5.md", "f3.md", "f4.md", "f6.md", "f7.md", "f8.md", "f9.md",
    ]);
    ensure!(
        tab_names(e, &known) == expected,
        "已开的 f5.md 应保持原位不重复、其余按吊栏顺序追加，期望 {expected:?}，实际 {:?}",
        tab_names(e, &known)
    );
    ensure!(
        selected_name(e, &known).as_deref() == Some("f9.md"),
        "选中的标签应是最新的 f9.md，实际 {:?}",
        selected_name(e, &known)
    );
    ensure!(
        changed(&before, &access_stamps(e)) == names(&["f9.md"]),
        "只有最新的 f9.md 应记访问（已开的 f5.md 也不变），实际变化 {:?}",
        changed(&before, &access_stamps(e))
    );

    // ④ 失败隔离：默认展示里有一个非 UTF-8 文件。
    close_all(e);
    let with_bad = names(&[
        "f1.md", "f2.md", "f3.md", "f4.md", "f5.md", "f6.md", "f7.md", "bad.txt", "f8.md",
    ]);
    prepare(e, &with_bad)?;
    let good = names(&["f3.md", "f4.md", "f5.md", "f6.md", "f7.md", "f8.md"]);
    let _ = dialogs::take_recorded();
    let before = access_stamps(e);
    press_latest(e);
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
    let errors = dialogs::take_recorded();
    ensure!(
        errors.len() == 1 && errors[0].contains("UTF-8"),
        "bad.txt 应有且仅有一条失败提示，实际 {errors:?}"
    );
    ensure!(
        changed(&before, &access_stamps(e)) == names(&["f8.md"]),
        "失败项不记访问，只有最新的 f8.md 变化，实际 {:?}",
        changed(&before, &access_stamps(e))
    );

    // ⑤ 吊栏为空：沿用原行为，展开吊栏、不建窗口。
    close_all(e);
    e.app(actions::hide_shelf);
    e.clear_files()?;
    press_latest(e);
    ensure!(
        e.wait_until(1.0, |app| app.shelf.is_visible()),
        "吊栏为空时 ⌃⌥Return 应展开吊栏"
    );
    e.spin(0.3);
    ensure!(
        e.app(|app| app.editors.window_count()) == 0,
        "吊栏为空时不应建窗口"
    );
    e.app(actions::hide_shelf);

    // ⑥ 回归：剪贴板历史快捷键、“＋”新建仍只打开单个文件。
    prepare(e, &nine)?;
    e.app(|app| hotkeys::trigger_for_e2e(app, HotkeyRole::Clipboard));
    ensure!(
        e.wait_until(2.0, |app| app
            .editors
            .has_window(CLIPBOARD_HISTORY_FILE_NAME)),
        "剪贴板历史快捷键应打开剪贴板历史"
    );
    e.spin(0.5);
    ensure!(
        e.app(|app| app.editors.window_count()) == 1,
        "剪贴板历史快捷键只应开 1 个窗口，实际 {}",
        e.app(|app| app.editors.window_count())
    );
    crate::editor::push_card_action(crate::editor::CardAction::NewTab);
    ensure!(
        e.wait_until(2.0, |app| app.editors.window_count() == 2),
        "“＋”新建只应再开 1 个窗口，实际 {}",
        e.app(|app| app.editors.window_count())
    );
    e.spin(0.3);
    ensure!(
        e.app(|app| app.editors.window_count()) == 2,
        "“＋”新建只应再开 1 个窗口，实际 {}",
        e.app(|app| app.editors.window_count())
    );
    close(e, CLIPBOARD_HISTORY_FILE_NAME)?;
    close_all(e);

    // ⑦ 任务单 17：默认展示数量按吊栏实际展开所在屏幕计算。注入屏幕几何：主屏之外再加一块左侧的
    //    窄屏（宽 800，只放得下 4 张），经触发角让吊栏在窄屏上真实展开；⌃⌥Return 打开的应是窄屏上
    //    默认展示的那几张（与主屏能放下的 7 张不同）。
    let result = default_shown_follows_expanded_screen(e, &nine, &known);
    e.app(|app| app.trigger.inject_screens(None));
    result
}

fn default_shown_follows_expanded_screen(e: &E2e, nine: &[String], known: &[String]) -> E2eResult {
    prepare(e, nine)?;
    let main = e.app(|app| {
        let f = objc2_app_kit::NSScreen::mainScreen(app.mtm)
            .unwrap()
            .frame();
        Rect {
            x: f.origin.x,
            y: f.origin.y,
            width: f.size.width,
            height: f.size.height,
        }
    });
    let narrow = Rect {
        x: main.x - 800.0,
        y: main.y,
        width: 800.0,
        height: main.height,
    };
    e.app(|app| {
        app.assistant.set_trigger_corner(TriggerCorner::TopLeft);
        app.trigger.inject_screens(Some(vec![main, narrow]));
    });
    for point in [
        Point {
            x: narrow.x + narrow.width / 2.0,
            y: narrow.y + narrow.height / 2.0,
        },
        Point {
            x: narrow.x + 5.0,
            y: narrow.y + narrow.height - 5.0,
        },
    ] {
        e.app(|app| {
            app.trigger.inject_pointer(Some((point, false)));
            crate::trigger::tick(app);
        });
    }
    ensure!(
        e.app(|app| app.shelf.is_visible()),
        "进入窄屏的触发角后吊栏应展开"
    );
    let panel = e.app(|app| app.shelf.panel_frame());
    ensure!(
        panel.x >= narrow.x && panel.x + panel.width <= narrow.x + narrow.width,
        "吊栏应展开在窄屏上，实际位置 {panel:?}"
    );
    let shown = e.app(|app| app.shelf.visible_card_titles());
    ensure!(
        !shown.is_empty() && shown.len() < NEWEST_SEVEN.len(),
        "测试前提：窄屏上默认展示应少于 7 张，实际 {shown:?}"
    );
    press_latest(e);
    ensure!(
        e.wait_until(2.0, |app| app.editors.window_count() >= shown.len()),
        "⌃⌥Return 后应打开窄屏上默认展示的 {shown:?}，实际窗口数 {}",
        e.app(|app| app.editors.window_count())
    );
    e.spin(0.5);
    ensure!(
        tab_names(e, known) == shown,
        "⌃⌥Return 应按吊栏实际展开的窄屏打开默认展示的 {shown:?}，实际 {:?}",
        tab_names(e, known)
    );
    Ok(())
}
