//! e2e 场景·打开、编辑、拖出与移出（任务单 04）：断言读取真实 AppKit 窗口与卡片视图。
//! 回收站在 e2e 里是内存实现（文件从存储目录消失即可，不污染真实废纸篓）。
//! 真实拖到访达列入人工清单。

use std::os::unix::fs::PermissionsExt;
use std::time::{Duration, SystemTime};

use super::{ensure, E2e, E2eResult};
use crate::app::actions;
use crate::dialogs;
use crate::editor;
use crate::hotkeys::HotkeyRole;
use objc2::Message;

/// 1×1 透明 PNG（能被 NSImage 解码）。
const TINY_PNG: [u8; 70] = [
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0xDA, 0x63, 0x64, 0x60, 0xF8, 0x5F,
    0x0F, 0x00, 0x02, 0x87, 0x01, 0x80, 0xEB, 0x47, 0xBA, 0x92, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

pub fn run(e: &mut E2e) -> E2eResult {
    let result = scenarios(e);
    cleanup(e);
    result
}

fn scenarios(e: &mut E2e) -> E2eResult {
    ensure!(
        e.app(|app| app.hotkeys.is_registered(HotkeyRole::Latest)),
        "打开最近文件的快捷键应已注册"
    );
    empty_store_opens_shelf(e)?;
    open_latest_text_and_restore(e)?;
    open_image_preview(e)?;
    tabs_share_one_window_group(e)?;
    plus_creates_markdown_note(e)?;
    new_tabs_append_in_open_order(e)?;
    same_file_single_window(e)?;
    edit_saves_to_disk(e)?;
    hot_reload_when_clean(e)?;
    became_key_keeps_order_until_tab_click(e)?;
    unsupported_encoding(e)?;
    drag_source_and_hover(e)?;
    remove_card(e)?;
    save_failure_blocks_close_and_remove(e)?;
    Ok(())
}

/// 写入文件并把访问时间记为“现在 + 偏移秒”（负为过去）。
fn seed(e: &E2e, name: &str, contents: &[u8], offset_secs: i64) -> E2eResult {
    std::fs::write(e.root().files_dir().join(name), contents)
        .map_err(|err| format!("写入 {name} 失败：{err}"))?;
    let now = SystemTime::now();
    let at = if offset_secs >= 0 {
        now + Duration::from_secs(offset_secs as u64)
    } else {
        now - Duration::from_secs(offset_secs.unsigned_abs())
    };
    e.app(|app| app.assistant.record_access_at(name, at))
        .map_err(|err| format!("记录访问失败：{err}"))
}

/// 模拟用户把文本窗口内容改成 `text`（与键盘输入同一条 textDidChange 路径）。
fn type_text(e: &E2e, name: &str, text: &str) -> E2eResult {
    let view = e
        .app(|app| app.editors.text_view(name))
        .ok_or(format!("{name} 应有文本窗口"))?;
    view.setString(&objc2_foundation::NSString::from_str(text));
    view.didChangeText();
    Ok(())
}

fn disk(e: &E2e, name: &str) -> String {
    std::fs::read_to_string(e.root().files_dir().join(name)).unwrap_or_default()
}

/// 吊栏卡片顺序（左旧右新），直接读核心门面。
fn names_in(app: &crate::app::App) -> Vec<String> {
    app.assistant
        .shelf_view()
        .map(|v| v.cards.into_iter().map(|c| c.name).collect())
        .unwrap_or_default()
}

fn shelf_names(e: &E2e) -> Vec<String> {
    e.app(|app| names_in(app))
}

/// 等某文件窗口出现。
fn wait_window(e: &E2e, name: &str) -> E2eResult {
    ensure!(
        e.wait_until(2.0, |app| app.editors.has_window(name)),
        "应出现 {name} 的窗口"
    );
    Ok(())
}

/// 关闭某文件窗口（走 performClose，即用户点关闭按钮的路径）。
fn close_window(e: &E2e, name: &str) -> E2eResult {
    if let Some(window) = e.app(|app| app.editors.window(name)) {
        window.performClose(None);
        ensure!(
            e.wait_until(2.0, |app| !app.editors.has_window(name)),
            "关闭 {name} 的窗口后应从表中移除"
        );
    }
    Ok(())
}

/// 让本应用回到非前台：打开窗口会激活应用，而后续场景（触发角）要求展开吊栏不激活本应用。
pub fn settle_inactive(e: &E2e) {
    use objc2_app_kit::NSApplication;
    let nsapp = NSApplication::sharedApplication(objc2::MainThreadMarker::new().unwrap());
    if nsapp.isActive() {
        nsapp.hide(None);
        e.spin(0.2);
        nsapp.unhideWithoutActivation();
        e.wait_until(1.0, |_| !nsapp.isActive());
    }
}

fn cleanup(e: &E2e) {
    let names: Vec<String> = e.app(|app| {
        [
            "note.txt", "p.png", "edit.txt", "gbk.txt", "late.txt", "tab2.txt", "ord1.txt",
            "ord2.txt", "ord3.txt", "ord4.txt", "ord5.txt",
        ]
        .iter()
        .filter(|n| app.editors.has_window(n))
        .map(|n| n.to_string())
        .collect()
    });
    // 恢复可能被改成只读的存储目录
    let _ = std::fs::set_permissions(e.root().files_dir(), std::fs::Permissions::from_mode(0o755));
    for name in names {
        let _ = close_window(e, &name);
    }
    e.app(actions::hide_shelf);
    let _ = e.clear_files();
    settle_inactive(e);
}

fn empty_store_opens_shelf(e: &E2e) -> E2eResult {
    e.clear_files()?;
    e.app(editor::open_latest);
    ensure!(
        e.wait_until(1.0, |app| app.shelf.is_visible()),
        "没有文件时打开最近文件应展开吊栏"
    );
    ensure!(
        e.app(|app| app.editors.window_count()) == 0,
        "没有文件时不应建窗口"
    );
    e.app(actions::hide_shelf);
    Ok(())
}

fn open_latest_text_and_restore(e: &E2e) -> E2eResult {
    e.clear_files()?;
    // older.txt 在 3 天之外（不在吊栏上）：⌃⌥Return 只打开吊栏默认展示的文件，这里只有 note.txt。
    // 多个文件的批量打开见 `latest_all.rs`。
    seed(e, "older.txt", b"older", -4 * 24 * 3600)?;
    seed(e, "note.txt", "第一行\n第二行".as_bytes(), -50)?;
    e.app(editor::open_latest);
    wait_window(e, "note.txt")?;
    e.spin(0.3);
    ensure!(
        e.app(|app| app.editors.window_count()) == 1,
        "应只有吊栏上的最近文件一个窗口，实际 {}",
        e.app(|app| app.editors.window_count())
    );
    ensure!(
        e.app(|app| app.editors.text_of("note.txt")) == Some("第一行\n第二行".to_string()),
        "窗口应载入文件全文"
    );
    let window = e.app(|app| app.editors.window("note.txt")).unwrap();
    let min = window.contentMinSize();
    ensure!(
        min.width == 620.0 && min.height == 420.0,
        "最小内容尺寸应为 620×420（标签栏显示时 frame 最小尺寸会增加标签栏高度），实际 {}×{}",
        min.width,
        min.height
    );
    let content = window.contentRectForFrameRect(window.frame()).size;
    ensure!(
        content.width == 1000.0 && content.height == 720.0,
        "初始内容尺寸应为 1000×720，实际 {}×{}",
        content.width,
        content.height
    );
    ensure!(
        window.title().to_string() == "note.txt",
        "窗口标题应为文件名"
    );
    ensure!(!e.app(|app| app.shelf.is_visible()), "打开文件后吊栏应收起");

    // 只有一个标签时标签栏也应可见（任务单 12）
    let tab_bar = window.tabGroup().map(|g| g.isTabBarVisible());
    if !e.wait_until(1.5, |_| {
        window.tabGroup().is_some_and(|g| g.isTabBarVisible())
    }) {
        return Err(format!("只有一个标签时标签栏应可见，实际 {tab_bar:?}"));
    }

    // 最小化以“已最小化”状态为准（任务单 15 实测）：窗口刚打开、应用激活与上屏尚在进行时
    // （解锁环境 isActive=false、遮挡状态不含 Visible），AppKit 会静默丢弃这次最小化，之后也不会补做；
    // 稍后再请求即生效（解锁环境约 0.5 秒后、锁屏环境约 1 秒后实测均可）。所以按状态等待，
    // 未生效就重新请求，最多 5 秒；仍不生效才记未验证。
    let mut minimized = false;
    for _ in 0..10 {
        window.miniaturize(None);
        if e.wait_until(0.5, |_| window.isMiniaturized()) {
            minimized = true;
            break;
        }
    }
    if !minimized {
        e.unverified("窗口最小化后再次打开应恢复", "5 秒内多次请求最小化均未生效");
    }
    e.app(editor::open_latest);
    ensure!(
        e.wait_until(3.0, |_| !window.isMiniaturized()),
        "再次打开应恢复最小化的窗口"
    );
    ensure!(window.isVisible(), "再次打开后窗口应可见");
    ensure!(
        e.app(|app| app.editors.window_count()) == 1,
        "恢复窗口不应新建窗口"
    );
    Ok(())
}

fn open_image_preview(e: &E2e) -> E2eResult {
    seed(e, "p.png", &TINY_PNG, -10)?;
    e.app(|app| editor::open_file(app, "p.png"));
    wait_window(e, "p.png")?;
    ensure!(
        e.app(|app| app.editors.image_loaded("p.png")) == Some(true),
        "图片窗口应含已载入图片的图片视图"
    );
    ensure!(
        e.app(|app| app.editors.text_of("p.png")).is_none(),
        "图片窗口不应是文本编辑窗口"
    );
    Ok(())
}

/// 窗口所在标签组里全部标签窗口（含自己），按标签顺序。
fn tabs_of(window: &objc2_app_kit::NSWindow) -> Vec<objc2::rc::Retained<objc2_app_kit::NSWindow>> {
    window
        .tabbedWindows()
        .map(|a| a.to_vec())
        .unwrap_or_else(|| vec![window.retain()])
}

/// 标签组里各标签的标题，按标签栏从左到右。
fn tab_titles(window: &objc2_app_kit::NSWindow) -> Vec<String> {
    tabs_of(window)
        .iter()
        .map(|t| t.title().to_string())
        .collect()
}

/// 复审3-3：新打开的标签固定追加在标签组末尾，顺序与打开顺序一致（不依赖 HashMap 遍历顺序）。
/// 连续打开 5 个文档（多文档提高“随机锚点”暴露顺序错误的概率），再断言整组顺序。
fn new_tabs_append_in_open_order(e: &E2e) -> E2eResult {
    let note = e
        .app(|app| app.editors.window("note.txt"))
        .ok_or("应有 note.txt 窗口")?;
    let mut expected = tab_titles(&note);
    for i in 1..=5 {
        let name = format!("ord{i}.txt");
        seed(e, &name, b"order", -5)?;
        e.app(|app| editor::open_file(app, &name));
        wait_window(e, &name)?;
        e.spin(0.05);
        expected.push(name);
    }
    let actual = tab_titles(&note);
    ensure!(
        actual == expected,
        "标签顺序应与打开顺序一致 {expected:?}，实际 {actual:?}"
    );
    for i in 1..=5 {
        close_window(e, &format!("ord{i}.txt"))?;
    }
    Ok(())
}

/// 任务单 12：文本、图片、另一文本都进同一标签组；再次打开已开的文档只切标签。
fn tabs_share_one_window_group(e: &E2e) -> E2eResult {
    seed(e, "tab2.txt", b"tab two", -5)?;
    e.app(|app| editor::open_file(app, "tab2.txt"));
    wait_window(e, "tab2.txt")?;
    let w = |n: &str| e.app(|app| app.editors.window(n)).unwrap();
    let (note, png, tab2) = (w("note.txt"), w("p.png"), w("tab2.txt"));
    let tabs = tabs_of(&tab2);
    ensure!(
        tabs.len() == 3,
        "三份文档应在同一标签组，实际 {} 个标签",
        tabs.len()
    );
    for win in [&note, &png, &tab2] {
        ensure!(
            tabs.iter().any(|t| std::ptr::eq(&**t, &**win)),
            "标签组应含 {}",
            win.title()
        );
    }
    let selected = |win: &objc2_app_kit::NSWindow| {
        win.tabGroup()
            .and_then(|g| g.selectedWindow())
            .map(|s| s.title().to_string())
    };
    ensure!(
        e.wait_until(1.5, |_| selected(&tab2).as_deref() == Some("tab2.txt")),
        "选中标签应是最后打开的 tab2.txt，实际 {:?}",
        selected(&tab2)
    );
    ensure!(
        tab2.tabGroup().is_some_and(|g| g.isTabBarVisible()),
        "多个标签时标签栏应可见"
    );
    // 再次打开第一个：数量不变、选中切到它
    e.app(|app| editor::open_file(app, "note.txt"));
    ensure!(
        e.wait_until(1.5, |_| selected(&note).as_deref() == Some("note.txt")),
        "再次打开应切到 note.txt 的标签，实际 {:?}",
        selected(&note)
    );
    ensure!(tabs_of(&note).len() == 3, "再次打开不应新增标签");
    ensure!(
        e.app(|app| app.editors.window_count()) == 3,
        "窗口表数量应不变"
    );
    // “＋”入口：响应链上应有原生“新建标签”动作（任务单 13 接入）
    let responds = note.delegate().is_some_and(|d| {
        use objc2::runtime::NSObjectProtocol;
        d.respondsToSelector(objc2::sel!(newWindowForTab:))
    });
    ensure!(
        responds,
        "窗口代理应响应 newWindowForTab:，标签栏才会显示“＋”"
    );
    // 关闭一个标签：只关视图，文件与吊栏仍在
    close_window(e, "tab2.txt")?;
    // 关闭后等几个事件泵周期，确认已关闭的标签不会“复活”成幽灵标签（任务单 13 排查出的缺陷）。
    e.spin(0.3);
    ensure!(
        tabs_of(&note).len() == 2,
        "关闭后标签组应剩 2 个，实际 {:?}",
        tab_titles(&note)
    );
    ensure!(
        e.root().files_dir().join("tab2.txt").exists()
            && shelf_names(e).contains(&"tab2.txt".to_string()),
        "关闭标签不应删除文件或移出吊栏"
    );
    Ok(())
}

/// 经原生“新建标签”动作触发：把标签栏“＋”按钮发出的选择子 `newWindowForTab:`
/// 发给窗口响应链上的窗口代理（与按钮动作同一选择子，不调用业务函数）。
/// 注：`NSApplication sendAction:to:from:` 走完整响应链时 AppKit 会额外凭空生成标签，
/// 与真实按钮路径不符，故只验证窗口→代理这一段；按钮本身的真实点击列入未验证。
fn press_plus(e: &E2e, from: &objc2_app_kit::NSWindow) {
    from.makeKeyAndOrderFront(None);
    e.spin(0.1);
    let delegate = from.delegate().expect("编辑窗口应有代理");
    let obj: &objc2::runtime::AnyObject = delegate.as_ref();
    // SAFETY: 代理实现了 newWindowForTab:（tabs_share_one_window_group 已断言可响应）。
    unsafe { objc2::msg_send![obj, newWindowForTab: Option::<&objc2::runtime::AnyObject>::None] }
}

/// 任务单 13：“＋”新建 Markdown 笔记——默认名“未命名”、MD 模板、不弹命名框、成为最新、
/// 在同一标签组的新标签打开并选中；连续两次按重名规则得到“未命名 2.md”。
fn plus_creates_markdown_note(e: &E2e) -> E2eResult {
    let _ = std::fs::remove_file(e.root().files_dir().join("未命名.md"));
    let _ = std::fs::remove_file(e.root().files_dir().join("未命名 2.md"));
    let note = e
        .app(|app| app.editors.window("note.txt"))
        .ok_or("应有 note.txt 窗口")?;
    let before = tabs_of(&note).len();
    let selected = |win: &objc2_app_kit::NSWindow| {
        win.tabGroup()
            .and_then(|g| g.selectedWindow())
            .map(|s| s.title().to_string())
    };
    for (i, expect) in ["未命名.md", "未命名 2.md"].into_iter().enumerate() {
        let anchor = e.app(|app| app.editors.window("note.txt")).unwrap();
        // 复审3-4：第 1 次在吊栏收起时“＋”，第 2 次在吊栏显示时“＋”；两种状态下吊栏数据都要立即更新。
        let shelf_shown = i == 1;
        if shelf_shown {
            e.app(actions::show_shelf);
            ensure!(
                e.wait_until(1.0, |app| app.shelf.is_visible()),
                "应先展开吊栏"
            );
        } else {
            ensure!(
                !e.app(|app| app.shelf.is_visible()),
                "第 1 次“＋”前吊栏应收起"
            );
        }
        let rebuilds = e.app(|app| app.shelf.rebuild_count());
        press_plus(e, &anchor);
        wait_window(e, expect)?;
        ensure!(
            e.wait_until(1.0, |app| app
                .shelf
                .card_titles()
                .last()
                .map(String::as_str)
                == Some(expect)),
            "“＋”新建后吊栏数据应立即含最新卡片 {expect}（吊栏{}），实际 {:?}",
            if shelf_shown { "显示中" } else { "收起" },
            e.app(|app| app.shelf.card_titles())
        );
        ensure!(
            e.app(|app| app.shelf.rebuild_count()) > rebuilds,
            "“＋”新建后吊栏应已重建卡片条"
        );
        ensure!(
            disk(e, expect) == "# 便签\n\n",
            "{expect} 应以 MD 模板落盘，实际 {:?}",
            disk(e, expect)
        );
        ensure!(
            shelf_names(e).last().map(String::as_str) == Some(expect),
            "{expect} 应是吊栏最新卡片，实际 {:?}",
            shelf_names(e)
        );
        let win = e.app(|app| app.editors.window(expect)).unwrap();
        ensure!(
            tabs_of(&win).len() == before + i + 1,
            "第 {} 次“＋”后标签组应有 {} 个标签，实际 {}（{:?}）",
            i + 1,
            before + i + 1,
            tabs_of(&win).len(),
            tabs_of(&win)
                .iter()
                .map(|t| t.title().to_string())
                .collect::<Vec<_>>()
        );
        ensure!(
            tabs_of(&win).iter().any(|t| std::ptr::eq(&**t, &*note)),
            "新标签应与原标签同组"
        );
        ensure!(
            tab_titles(&win).last().map(String::as_str) == Some(expect),
            "“＋”新建的 {expect} 应在标签组末尾，实际 {:?}",
            tab_titles(&win)
        );
        ensure!(
            e.wait_until(1.5, |_| selected(&win).as_deref() == Some(expect)),
            "新标签应被选中，实际 {:?}",
            selected(&win)
        );
    }
    for name in ["未命名.md", "未命名 2.md"] {
        close_window(e, name)?;
        e.app(|app| app.assistant.remove_file(name)).ok();
    }
    Ok(())
}

fn same_file_single_window(e: &E2e) -> E2eResult {
    let before = e.app(|app| app.editors.window_count());
    for _ in 0..2 {
        e.app(|app| editor::open_file(app, "note.txt"));
        e.spin(0.1);
    }
    ensure!(
        e.app(|app| app.editors.window_count()) == before,
        "同一文件重复打开不应新建窗口"
    );
    Ok(())
}

fn edit_saves_to_disk(e: &E2e) -> E2eResult {
    type_text(e, "note.txt", "改过的内容\n中文 ✓")?;
    ensure!(
        disk(e, "note.txt") == "第一行\n第二行",
        "停顿 0.35 秒之前不应落盘"
    );
    ensure!(
        e.app(|app| app.editors.is_dirty("note.txt")) == Some(true),
        "改动后应标记未保存"
    );
    ensure!(
        e.wait_until(2.0, |_| disk(e, "note.txt") == "改过的内容\n中文 ✓"),
        "编辑停顿后磁盘内容应与窗口一致，实际 {:?}",
        disk(e, "note.txt")
    );
    ensure!(
        e.wait_until(1.0, |app| app.editors.is_dirty("note.txt") == Some(false)),
        "保存后应清除未保存标记"
    );
    let status = e.app(|app| app.editors.status_of("note.txt")).unwrap();
    ensure!(
        status.starts_with("已自动保存") && status.ends_with("UTF-8"),
        "状态行应显示已自动保存，实际 {status:?}"
    );
    ensure!(
        !disk(e, "note.txt").starts_with('\u{FEFF}'),
        "应保存为无 BOM 的 UTF-8"
    );
    Ok(())
}

fn hot_reload_when_clean(e: &E2e) -> E2eResult {
    // 外部（如剪贴板历史）改写磁盘内容：无未保存改动 → 窗口自动载入
    std::fs::write(e.root().files_dir().join("note.txt"), "外部写入")
        .map_err(|err| err.to_string())?;
    ensure!(
        e.wait_until(2.0, |app| app.editors.text_of("note.txt")
            == Some("外部写入".to_string())),
        "无未保存改动时应热重载磁盘内容"
    );
    // 有未保存改动时不覆盖
    type_text(e, "note.txt", "本地未保存")?;
    std::fs::write(e.root().files_dir().join("note.txt"), "又一次外部写入")
        .map_err(|err| err.to_string())?;
    e.spin(0.2);
    ensure!(
        e.app(|app| app.editors.text_of("note.txt")) == Some("本地未保存".to_string()),
        "有未保存改动时不应被磁盘内容覆盖"
    );
    ensure!(
        e.wait_until(2.0, |_| disk(e, "note.txt") == "本地未保存"),
        "未保存改动应在停顿后保存"
    );
    Ok(())
}

/// 窗口成为前台（成为 key）不再记访问（规格 v1.5，取代原版“窗口成为前台即记访问”）；
/// 用户用鼠标点击它的标签才记访问、成为最新。
fn became_key_keeps_order_until_tab_click(e: &E2e) -> E2eResult {
    // 此刻最新是刚保存的 note.txt；让 p.png 窗口成为前台后它不应因此成为最新
    ensure!(
        shelf_names(e).last().map(String::as_str) == Some("note.txt"),
        "保存后 note.txt 应是最新，实际 {:?}",
        shelf_names(e)
    );
    let window = e.app(|app| app.editors.window("p.png")).unwrap();
    window.makeKeyAndOrderFront(None);
    if e.screen_locked() || !e.wait_until(1.5, |_| window.isKeyWindow()) {
        // 本环境无法让窗口真的成为 key（屏幕锁定等）：改为发出系统在窗口成为 key 时会发的同一条
        // 通知，仍经过窗口代理的完整路径；“真实成为 key”这一前提登记为未验证（任务单 15）。
        e.unverified(
            "窗口成为前台后访问顺序不变（真实成为 key）",
            "窗口未能真正成为 key，改发 NSWindowDidBecomeKeyNotification",
        );
        super::single_click::post_became_key(&window);
    }
    e.spin(0.5);
    ensure!(
        shelf_names(e).last().map(String::as_str) == Some("note.txt"),
        "窗口成为前台不应记访问（note.txt 仍应是最新），实际 {:?}",
        shelf_names(e)
    );
    let known: Vec<String> = e.app(|app| {
        names_in(app)
            .into_iter()
            .filter(|n| app.editors.has_window(n))
            .collect()
    });
    let hit = super::single_click::click_tab(e, "p.png", &known)?;
    ensure!(
        hit.ends_with("NSTabButton"),
        "标签栏上 p.png 的位置应命中标签按钮，实际 {hit}"
    );
    let is_latest =
        |app: &mut crate::app::App| names_in(app).last().map(String::as_str) == Some("p.png");
    ensure!(
        e.wait_until(1.5, is_latest),
        "鼠标点击 p.png 的标签后它应成为最新，实际 {:?}",
        shelf_names(e)
    );
    Ok(())
}

fn unsupported_encoding(e: &E2e) -> E2eResult {
    seed(e, "gbk.txt", &[0xC4, 0xE3, 0xBA, 0xC3], -5)?;
    let _ = dialogs::take_recorded();
    e.app(|app| editor::open_file(app, "gbk.txt"));
    let recorded = dialogs::take_recorded();
    ensure!(
        recorded == vec!["文件不是 UTF-8 或带 BOM 的 UTF-16 文本。请转换编码后导入。".to_string()],
        "编码不支持应提示，实际 {recorded:?}"
    );
    ensure!(
        !e.app(|app| app.editors.has_window("gbk.txt")),
        "编码不支持不应建窗口"
    );
    ensure!(e.app(|app| app.shelf.is_visible()), "打开失败后应展开吊栏");
    e.app(actions::hide_shelf);
    Ok(())
}

/// 在吊栏上找到某文件的卡片后执行操作。
fn with_card<R>(e: &E2e, name: &str, f: impl FnOnce(&crate::shelf::Card) -> R) -> Option<R> {
    e.app(|app| app.shelf.cards().iter().find(|c| c.title() == name).map(f))
}

fn show_shelf(e: &E2e) -> E2eResult {
    e.app(actions::show_shelf);
    ensure!(
        e.wait_until(1.0, |app| app.shelf.is_visible()),
        "展开后吊栏应可见"
    );
    Ok(())
}

fn drag_source_and_hover(e: &E2e) -> E2eResult {
    show_shelf(e)?;
    let config =
        with_card(e, "note.txt", |c| c.drag_source_config()).ok_or("吊栏上应有 note.txt 卡片")?;
    ensure!(config.is_dragging_source, "卡片应是拖拽源");
    ensure!(config.mask_is_copy, "拖拽操作掩码应为复制");
    ensure!(config.item_is_file_url, "拖出项应是文件 URL");
    let expected = e.root().files_dir().join("note.txt");
    ensure!(
        std::fs::canonicalize(&config.item_path).ok() == std::fs::canonicalize(&expected).ok(),
        "拖出的文件 URL 应指向托管文件，实际 {}",
        config.item_path
    );

    ensure!(
        with_card(e, "note.txt", |c| c.close_button_hidden()) == Some(true),
        "未悬停时 × 应隐藏"
    );
    with_card(e, "note.txt", |c| c.set_hovered(true));
    ensure!(
        with_card(e, "note.txt", |c| c.close_button_hidden()) == Some(false),
        "悬停时应显示 ×"
    );
    with_card(e, "note.txt", |c| c.set_hovered(false));
    ensure!(
        with_card(e, "note.txt", |c| c.close_button_hidden()) == Some(true),
        "移开后 × 应隐藏"
    );

    // 点击卡片 = 打开吊栏当前显示的全部卡片（任务单 14）：已有窗口的不重复，并收起吊栏
    let windows = e.app(|app| app.editors.window_count());
    let to_open = e.app(|app| {
        app.shelf
            .visible_card_names()
            .iter()
            .filter(|n| !app.editors.has_window(n))
            .count()
    });
    with_card(e, "note.txt", |c| c.click());
    ensure!(
        e.wait_until(1.0, |app| !app.shelf.is_visible()),
        "点击卡片后吊栏应收起"
    );
    ensure!(
        e.wait_until(1.0, |app| app.editors.window_count() == windows + to_open),
        "点击已打开文件的卡片只应补开其余可见文件（{to_open} 个），不应重复开窗口，实际 {} 个",
        e.app(|app| app.editors.window_count())
    );
    Ok(())
}

fn remove_card(e: &E2e) -> E2eResult {
    // p.png 有预览窗口：点 × → 文件移出、窗口关闭、卡片消失；访问记录不变
    show_shelf(e)?;
    let history = e.root().files_dir().join(".access-history.json");
    // 只比较被移出文件自己的访问时间。
    let stamp = |text: &str| {
        text.split("\"p.png\":")
            .nth(1)
            .map(|rest| rest.split([',', '}']).next().unwrap_or("").to_string())
    };
    let before = stamp(&std::fs::read_to_string(&history).map_err(|err| err.to_string())?);
    ensure!(before.is_some(), "移出前 p.png 应有访问记录");
    with_card(e, "p.png", |c| c.click_close()).ok_or("吊栏上应有 p.png 卡片")?;
    ensure!(
        e.wait_until(2.0, |_| !e.root().files_dir().join("p.png").exists()),
        "移出后文件应离开存储目录"
    );
    ensure!(
        e.wait_until(2.0, |app| !app.editors.has_window("p.png")),
        "移出后对应窗口应关闭"
    );
    ensure!(
        e.wait_until(2.0, |app| !app
            .shelf
            .card_titles()
            .contains(&"p.png".to_string())),
        "移出后吊栏应不再有该卡片"
    );
    ensure!(
        stamp(&std::fs::read_to_string(&history).map_err(|err| err.to_string())?) == before,
        "移出不应改被移出文件的访问记录"
    );
    e.app(actions::hide_shelf);
    Ok(())
}

fn save_failure_blocks_close_and_remove(e: &E2e) -> E2eResult {
    seed(e, "edit.txt", "原文".as_bytes(), -1)?;
    e.app(|app| editor::open_file(app, "edit.txt"));
    wait_window(e, "edit.txt")?;
    let dir = e.root().files_dir();
    let set_mode = |mode| std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode));

    // 存储目录只读：保存失败
    set_mode(0o555).map_err(|err| err.to_string())?;
    let _ = dialogs::take_recorded();
    type_text(e, "edit.txt", "改了但存不下")?;
    ensure!(
        e.wait_until(2.0, |app| app
            .editors
            .status_of("edit.txt")
            .is_some_and(|s| s.starts_with("保存失败："))),
        "保存失败应在窗口内显示，实际 {:?}",
        e.app(|app| app.editors.status_of("edit.txt"))
    );
    ensure!(
        e.app(|app| app.editors.is_dirty("edit.txt")) == Some(true),
        "保存失败后改动仍应标记未保存"
    );

    // 关闭被拦下
    let window = e.app(|app| app.editors.window("edit.txt")).unwrap();
    window.performClose(None);
    e.spin(0.2);
    ensure!(
        e.app(|app| app.editors.has_window("edit.txt")),
        "保存失败时窗口不应关闭"
    );
    let recorded = dialogs::take_recorded();
    ensure!(
        recorded.contains(
            &"文件尚未保存，窗口将保留。请检查存储目录和可用空间，然后重试。".to_string()
        ),
        "应提示窗口将保留，实际 {recorded:?}"
    );

    // 移出被拦下：提示、文件与窗口保持原状
    show_shelf(e)?;
    with_card(e, "edit.txt", |c| c.click_close()).ok_or("吊栏上应有 edit.txt 卡片")?;
    ensure!(
        e.wait_until(2.0, |_| dialogs::take_recorded()
            .contains(&"当前修改保存失败，请先处理编辑窗口。".to_string())),
        "移出前保存失败应提示"
    );
    ensure!(
        dir.join("edit.txt").exists() && e.app(|app| app.editors.has_window("edit.txt")),
        "保存失败时不应移出，窗口也应保留"
    );

    // 恢复可写：关闭时强制保存并成功
    set_mode(0o755).map_err(|err| err.to_string())?;
    window.performClose(None);
    ensure!(
        e.wait_until(2.0, |app| !app.editors.has_window("edit.txt")),
        "可写后关闭窗口应成功"
    );
    ensure!(
        disk(e, "edit.txt") == "改了但存不下",
        "关闭前应强制保存，实际 {:?}",
        disk(e, "edit.txt")
    );
    e.app(actions::hide_shelf);
    Ok(())
}
