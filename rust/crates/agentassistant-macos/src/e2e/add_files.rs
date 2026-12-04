//! e2e 场景·添加文件（任务单 03）：右键菜单与“＋”按钮的菜单结构、粘贴/拖入（用独立的命名剪贴板，
//! 绝不碰用户的通用剪贴板）、导入与错误合并、新建文档、系统“用此应用打开”。
//! 断言读取真实结果：存储目录里的文件内容、吊栏上的卡片、右键菜单的真实菜单项。

use agentassistant_core::testing::TempDir;
use objc2::AnyThread;
use objc2_app_kit::{
    NSApplication, NSBitmapImageRep, NSPasteboard, NSPasteboardTypeFileURL, NSPasteboardTypePNG,
    NSPasteboardTypeString, NSPasteboardTypeTIFF,
};
use objc2_foundation::{NSData, NSString, NSURL};

use super::{ensure, E2e, E2eResult};
use crate::add_files;
use crate::dialogs;

/// 1×1 透明 PNG。
const TINY_PNG: [u8; 70] = [
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0xDA, 0x63, 0x64, 0x60, 0xF8, 0x5F,
    0x0F, 0x00, 0x02, 0x87, 0x01, 0x80, 0xEB, 0x47, 0xBA, 0x92, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

pub fn run(e: &mut E2e) -> E2eResult {
    menu_structure(e)?;
    paste_text_and_images(e)?;
    paste_and_import_files(e)?;
    create_documents(e)?;
    open_with_this_app(e)?;
    Ok(())
}

/// 存储目录里的全部托管文件名（排序后）。
fn stored_names(e: &E2e) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(e.root().files_dir())
        .map(|dir| {
            dir.flatten()
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .filter(|name| !name.starts_with('.'))
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

fn stored(e: &E2e, name: &str) -> Result<Vec<u8>, String> {
    std::fs::read(e.root().files_dir().join(name)).map_err(|err| format!("读取 {name} 失败：{err}"))
}

/// 吊栏当前最新（最右）一张卡片的文件名。
fn newest_card(e: &E2e) -> Option<String> {
    e.app(|app| app.shelf.card_titles().pop())
}

/// 把内容交给吊栏的粘贴/拖入入口，等待吊栏刷新。
fn receive(e: &E2e, pasteboard: &NSPasteboard) {
    e.app(|app| add_files::receive_pasteboard(app, pasteboard));
    e.spin(0.1);
}

/// 一块全新的命名剪贴板（不影响通用剪贴板）。
fn private_pasteboard() -> objc2::rc::Retained<NSPasteboard> {
    let pb = NSPasteboard::pasteboardWithUniqueName();
    pb.clearContents();
    pb
}

fn menu_structure(e: &E2e) -> E2eResult {
    let titles = e.app(|app| app.menu.titles());
    ensure!(
        titles.iter().any(|t| t == "新建") && titles.iter().any(|t| t == "导入文件…"),
        "右键菜单应含“新建”与“导入文件…”，实际 {titles:?}"
    );
    let expected = ["MD 文档", "TXT 文档", "JSON 文档", "XML 文档", "CSV 文档"];
    let right_click = e.app(|app| app.menu.submenu_titles("新建"));
    ensure!(
        right_click == expected,
        "右键菜单“新建”子项不符，实际 {right_click:?}"
    );

    // 吊栏“＋”按钮菜单：新建子项同上，末项为“导入文件…”。
    let (plus_top, plus_sub) = e.app(|app| {
        let menu = app.add_files.plus_menu();
        (menu.titles(), menu.submenu_titles("新建"))
    });
    ensure!(
        plus_top == ["新建", "导入文件…"],
        "“＋”菜单顶层应为 新建、导入文件…，实际 {plus_top:?}"
    );
    ensure!(
        plus_sub == expected,
        "“＋”菜单“新建”子项不符，实际 {plus_sub:?}"
    );

    // “＋”按钮：存在、宽 28、位于卡片条右侧。
    e.clear_files()?;
    e.app(crate::app::actions::show_shelf);
    let (button, strip) =
        e.app(|app| (app.shelf.add_button_frame(), app.shelf.strip_screen_rect()));
    ensure!(
        button.width == 28.0,
        "“＋”按钮宽应为 28，实际 {}",
        button.width
    );
    ensure!(
        button.x > strip.width && button.x + button.width <= e.app(|a| a.shelf.panel_frame().width),
        "“＋”按钮应在卡片条右侧、吊栏内，实际 {button:?}"
    );
    // 空吊栏也有“＋”按钮（上面已在空目录下断言了 frame），收起以便后续场景。
    e.app(crate::app::actions::hide_shelf);
    Ok(())
}

fn paste_text_and_images(e: &E2e) -> E2eResult {
    e.clear_files()?;

    // 粘贴文字 → 便签-<戳>.md，内容一致，吊栏展开且它是最新卡片。
    let text = "# 中文\n\n**内容**🙂";
    let pb = private_pasteboard();
    pb.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString });
    receive(e, &pb);
    let names = stored_names(e);
    ensure!(
        names.len() == 1 && names[0].starts_with("便签-") && names[0].ends_with(".md"),
        "粘贴文字应生成 便签-<戳>.md，实际 {names:?}"
    );
    ensure!(
        stored(e, &names[0])? == text.as_bytes(),
        "便签内容应与粘贴文字一致"
    );
    ensure!(e.app(|app| app.shelf.is_visible()), "添加成功后吊栏应展开");
    ensure!(
        newest_card(e).as_deref() == Some(names[0].as_str()),
        "便签应是最新卡片，实际 {:?}",
        newest_card(e)
    );

    // 粘贴 PNG → 截图-<戳>.png，字节一致。
    let pb = private_pasteboard();
    let data = NSData::with_bytes(&TINY_PNG);
    pb.setData_forType(Some(&data), unsafe { NSPasteboardTypePNG });
    receive(e, &pb);
    let pngs: Vec<String> = stored_names(e)
        .into_iter()
        .filter(|n| n.starts_with("截图-") && n.ends_with(".png"))
        .collect();
    ensure!(pngs.len() == 1, "粘贴 PNG 应生成一张截图，实际 {pngs:?}");
    ensure!(stored(e, &pngs[0])? == TINY_PNG, "截图字节应与 PNG 一致");
    ensure!(
        newest_card(e).as_deref() == Some(pngs[0].as_str()),
        "截图应是最新卡片"
    );

    // 粘贴 TIFF → 转成 PNG 文件。
    let rep =
        NSBitmapImageRep::initWithData(NSBitmapImageRep::alloc(), &NSData::with_bytes(&TINY_PNG))
            .ok_or("无法解码测试 PNG")?;
    let tiff = rep.TIFFRepresentation().ok_or("无法生成 TIFF")?;
    let pb = private_pasteboard();
    pb.setData_forType(Some(&tiff), unsafe { NSPasteboardTypeTIFF });
    let before = stored_names(e);
    receive(e, &pb);
    let added: Vec<String> = stored_names(e)
        .into_iter()
        .filter(|n| !before.contains(n))
        .collect();
    ensure!(
        added.len() == 1 && added[0].starts_with("截图-") && added[0].ends_with(".png"),
        "粘贴 TIFF 应生成 截图-<戳>.png，实际 {added:?}"
    );
    ensure!(
        stored(e, &added[0])?.starts_with(PNG_SIGNATURE),
        "TIFF 应已转成 PNG"
    );

    // 什么都没有：提示原文案，不新增文件。
    let before = stored_names(e);
    dialogs::take_recorded();
    receive(e, &private_pasteboard());
    ensure!(
        dialogs::take_recorded() == ["剪贴板中没有可挂载的文件、图片或文字。"],
        "空剪贴板应提示“剪贴板中没有可挂载的文件、图片或文字。”"
    );
    ensure!(stored_names(e) == before, "空剪贴板不应新增文件");
    e.app(crate::app::actions::hide_shelf);
    Ok(())
}

fn paste_and_import_files(e: &E2e) -> E2eResult {
    e.clear_files()?;
    let external = TempDir::new("e2e-add-files-src");
    let good = external.path().join("资料.md");
    let bad = external.path().join("工具.exe");
    std::fs::write(&good, "# 资料").map_err(|err| err.to_string())?;
    std::fs::write(&bad, "MZ").map_err(|err| err.to_string())?;

    // 文件 URL 优先于同时存在的文字；不支持的文件给出原文案；原文件保留。
    let pb = private_pasteboard();
    let url = NSURL::fileURLWithPath(&NSString::from_str(&good.to_string_lossy()));
    let url_text = url.absoluteString().ok_or("无法生成文件 URL")?;
    pb.setString_forType(&url_text, unsafe { NSPasteboardTypeFileURL });
    pb.setString_forType(&NSString::from_str("不应变成便签"), unsafe {
        NSPasteboardTypeString
    });
    receive(e, &pb);
    ensure!(
        stored_names(e) == ["资料.md"],
        "文件 URL 应导入且不生成便签，实际 {:?}",
        stored_names(e)
    );
    ensure!(
        stored(e, "资料.md")? == "# 资料".as_bytes(),
        "导入内容应一致"
    );
    ensure!(good.exists(), "原文件应保留");

    let pb = private_pasteboard();
    let bad_url = NSURL::fileURLWithPath(&NSString::from_str(&bad.to_string_lossy()));
    let bad_url_text = bad_url.absoluteString().ok_or("无法生成文件 URL")?;
    pb.setString_forType(&bad_url_text, unsafe { NSPasteboardTypeFileURL });
    dialogs::take_recorded();
    receive(e, &pb);
    ensure!(
        dialogs::take_recorded() == ["不支持这个文件：工具.exe"],
        "不支持的文件应提示“不支持这个文件：工具.exe”"
    );

    // 再导入同名文件：重名避让，不覆盖。
    e.app(|app| add_files::import_paths(app, std::slice::from_ref(&good)));
    ensure!(
        stored_names(e) == ["资料 2.md", "资料.md"],
        "重名导入应避让，实际 {:?}",
        stored_names(e)
    );
    e.app(crate::app::actions::hide_shelf);
    Ok(())
}

/// 关闭某文件的编辑窗口（走用户点关闭按钮的路径）。
fn close_editor(e: &E2e, name: &str) -> E2eResult {
    if let Some(window) = e.app(|app| app.editors.window(name)) {
        window.performClose(None);
        ensure!(
            e.wait_until(2.0, |app| !app.editors.has_window(name)),
            "{name} 的窗口应能关闭"
        );
    }
    Ok(())
}

fn create_documents(e: &E2e) -> E2eResult {
    e.clear_files()?;

    // 经菜单项“点击”：名称输入“周报” → 周报.md，初始内容 `# 便签`，且成为最新卡片。
    dialogs::script_next_prompt(Some("周报"));
    let action = e
        .app(|app| app.menu.submenu_action("新建", "MD 文档"))
        .ok_or("找不到“新建 → MD 文档”")?;
    e.app(action);
    e.spin(0.1);
    ensure!(
        stored_names(e) == ["周报.md"] && stored(e, "周报.md")? == "# 便签\n\n".as_bytes(),
        "新建 MD 应生成 周报.md 且内容为“# 便签”，实际 {:?}",
        stored_names(e)
    );
    ensure!(
        newest_card(e).as_deref() == Some("周报.md"),
        "新建后新文件应成为最新卡片"
    );
    ensure!(
        e.app(|app| app.editors.has_window("周报.md")),
        "新建文档后应打开其编辑窗口（原版行为）"
    );
    close_editor(e, "周报.md")?;

    // 默认名称“未命名”，五种初始内容。
    let cases = [
        ("TXT 文档", "未命名.txt", ""),
        ("JSON 文档", "未命名.json", "{\n  \"note\": \"\"\n}\n"),
        (
            "XML 文档",
            "未命名.xml",
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<note>\n  <text></text>\n</note>\n",
        ),
        ("CSV 文档", "未命名.csv", "名称,内容\n便签,\n"),
    ];
    for (item, name, content) in cases {
        let action = e
            .app(|app| app.add_files.plus_menu().submenu_action("新建", item))
            .ok_or_else(|| format!("找不到“＋”菜单的 {item}"))?;
        e.app(action);
        e.spin(0.1);
        ensure!(
            stored(e, name)? == content.as_bytes(),
            "{name} 初始内容不符"
        );
        ensure!(
            newest_card(e).as_deref() == Some(name),
            "{name} 应是最新卡片，实际 {:?}",
            newest_card(e)
        );
        ensure!(
            e.app(|app| app.editors.has_window(name)),
            "{name} 新建后应打开编辑窗口"
        );
        close_editor(e, name)?;
    }

    // 取消：不新增文件。
    let before = stored_names(e);
    dialogs::script_next_prompt(None);
    let action = e
        .app(|app| app.menu.submenu_action("新建", "MD 文档"))
        .ok_or("找不到“新建 → MD 文档”")?;
    e.app(action);
    ensure!(stored_names(e) == before, "取消新建不应产生文件");
    e.app(crate::app::actions::hide_shelf);
    super::open_edit::settle_inactive(e);
    Ok(())
}

fn open_with_this_app(e: &E2e) -> E2eResult {
    e.clear_files()?;
    let external = TempDir::new("e2e-open-with");
    let file = external.path().join("外部.json");
    std::fs::write(&file, "{}").map_err(|err| err.to_string())?;

    ensure!(
        e.app(|app| NSApplication::sharedApplication(app.mtm)
            .delegate()
            .is_some()),
        "应用委托应已登记（接收“用此应用打开”）"
    );
    // 委托回调只把文件排队，事件泵随后按导入处理。
    add_files::queue_open_files(vec![file.clone()]);
    ensure!(
        e.wait_until(2.0, |_| stored_names_exist(e, "外部.json")),
        "“用此应用打开”的文件应被导入"
    );
    ensure!(file.exists(), "原文件应保留");
    e.app(crate::app::actions::hide_shelf);
    Ok(())
}

fn stored_names_exist(e: &E2e, name: &str) -> bool {
    e.root().files_dir().join(name).exists()
}
