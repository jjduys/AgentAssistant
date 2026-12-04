//! 添加文件（任务单 03）：粘贴、拖入、导入、新建、系统“用此应用打开”。
//!
//! 职责：把剪贴板/拖放/导入面板/系统打开请求翻译成核心门面的调用，并把结果画到界面上
//! （添加成功后展开吊栏，失败合并成一条提示）。业务规则全在核心 `assistant/files.rs`。
//!
//! - [`section`]：右键菜单“新建”子菜单（MD/TXT/JSON/XML/CSV 文档）与“导入文件…”；
//! - [`AddFiles::plus_menu_action`] 与吊栏“＋”按钮共用同一组菜单项（按钮在 `shelf/add_button.rs`）；
//! - [`receive_pasteboard`]：⌘V 与拖入共用的入口（`shelf/drop_canvas.rs` 调用）；
//! - [`tick`]：事件泵钩子，处理系统“用此应用打开”排队的文件。

use std::cell::{Cell, RefCell};
use std::path::PathBuf;

use agentassistant_core::assistant::{AddReport, PasteContent};
use agentassistant_core::documents::{
    new_document_dialog_title, new_document_menu_title, DEFAULT_NEW_DOCUMENT_NAME,
    NEW_DOCUMENT_EXTENSIONS,
};
use agentassistant_core::store::SUPPORTED_EXTENSIONS;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{define_class, msg_send, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSApplicationDelegate, NSApplicationDelegateReply, NSApplicationTerminateReply,
    NSBitmapImageFileType, NSBitmapImageRep, NSModalResponseOK, NSOpenPanel, NSPasteboard,
    NSPasteboardTypeFileURL, NSPasteboardTypePNG, NSPasteboardTypeString, NSPasteboardTypeTIFF,
};
use objc2_foundation::{NSArray, NSDictionary, NSObject, NSObjectProtocol, NSString, NSURL};
use tray_icon::menu::MenuId;

use crate::app::actions::QuitCheck;
use crate::app::{actions, with_app, App};
use crate::dialogs;
use crate::menu::{self, ContextMenu, MenuAction, MenuBuilder};

thread_local! {
    /// 退出询问时 App 被占用，已答复 `TerminateLater`，等借用释放后重新检查。
    static TERMINATE_PENDING: Cell<bool> = const { Cell::new(false) };
    /// 系统“用此应用打开”送来、尚未导入的文件（委托回调只入队，事件泵里再处理，避免重入）。
    static PENDING_OPEN: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
}

define_class!(
    /// 应用委托：“用此应用打开”（`application:openFiles:`，按导入处理）、退出保护、关闭最后窗口不退出、Reopen 展开吊栏。
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "AgentAssistantRSOpenFilesDelegate"]
    pub struct OpenFilesDelegate;

    unsafe impl NSObjectProtocol for OpenFilesDelegate {}

    unsafe impl NSApplicationDelegate for OpenFilesDelegate {
        #[unsafe(method(application:openFiles:))]
        fn application_open_files(&self, sender: &NSApplication, filenames: &NSArray<NSString>) {
            let paths: Vec<PathBuf> = filenames
                .iter()
                .map(|name| PathBuf::from(name.to_string()))
                .collect();
            queue_open_files(paths);
            sender.replyToOpenOrPrint(NSApplicationDelegateReply::Success);
        }

        /// 退出保护：睡眠切换中或有编辑窗口保存失败时取消退出（见 `actions::check_quit`）。
        /// App 正被占用（重入）时不放行：返回 `TerminateLater`，借用释放后重新检查再答复（见 [`terminate_reply`]）。
        #[unsafe(method(applicationShouldTerminate:))]
        fn application_should_terminate(
            &self,
            _sender: &NSApplication,
        ) -> NSApplicationTerminateReply {
            terminate_reply()
        }

        /// 关闭最后一个窗口不退出（附属应用靠菜单栏图标常驻）。
        #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
        fn application_should_terminate_after_last_window_closed(
            &self,
            _sender: &NSApplication,
        ) -> bool {
            false
        }

        /// 再次启动已运行的应用（Reopen）：展开吊栏。
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn application_should_handle_reopen(
            &self,
            _sender: &NSApplication,
            _has_visible: bool,
        ) -> bool {
            with_app(actions::show_shelf);
            true
        }
    }
);

/// 添加文件的外壳状态：应用委托与吊栏“＋”按钮菜单。
#[derive(Default)]
pub struct AddFiles {
    /// 应用委托（NSApplication 只弱引用委托，需在这里持有）。
    _delegate: Option<Retained<OpenFilesDelegate>>,
    /// 吊栏“＋”按钮弹出的菜单，首次需要时构建。
    plus_menu: Option<ContextMenu>,
}

impl AddFiles {
    /// 装配：登记应用委托，使系统“用此应用打开”走导入。输入：主线程标记。
    pub fn new(mtm: MainThreadMarker) -> Self {
        let delegate: Retained<OpenFilesDelegate> =
            unsafe { msg_send![mtm.alloc::<OpenFilesDelegate>(), init] };
        NSApplication::sharedApplication(mtm)
            .setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        Self {
            _delegate: Some(delegate),
            plus_menu: None,
        }
    }

    /// 吊栏“＋”菜单（没有则先构建）。
    pub fn plus_menu(&mut self) -> &ContextMenu {
        self.plus_menu
            .get_or_insert_with(|| menu::build_with(add_items))
    }

    /// “＋”菜单里某个菜单项的动作（事件泵分发菜单点击时调用）。
    pub fn plus_menu_action(&self, id: &MenuId) -> Option<MenuAction> {
        self.plus_menu.as_ref()?.action_for(id)
    }
}

/// 新建子菜单与导入项，右键菜单与“＋”菜单共用。
fn add_items(menu: &mut MenuBuilder) {
    let new_items: [(String, MenuAction); 5] = [
        (new_document_menu_title("md"), new_md),
        (new_document_menu_title("txt"), new_txt),
        (new_document_menu_title("json"), new_json),
        (new_document_menu_title("xml"), new_xml),
        (new_document_menu_title("csv"), new_csv),
    ];
    debug_assert!(NEW_DOCUMENT_EXTENSIONS.len() == new_items.len());
    menu.submenu("新建", &new_items);
    menu.item("导入文件…", true, choose_files);
}

/// 右键菜单分区：新建、导入文件…，后接分隔线。
pub fn section(_app: &App, menu: &mut MenuBuilder) {
    add_items(menu);
    menu.separator();
}

fn new_md(app: &mut App) {
    create_document(app, "md");
}
fn new_txt(app: &mut App) {
    create_document(app, "txt");
}
fn new_json(app: &mut App) {
    create_document(app, "json");
}
fn new_xml(app: &mut App) {
    create_document(app, "xml");
}
fn new_csv(app: &mut App) {
    create_document(app, "csv");
}

/// 展开吊栏，并在有失败时合并成一条错误提示。
fn finish(app: &mut App, report: &AddReport, expand: bool) {
    if expand {
        actions::show_shelf(app);
    }
    if let Some(message) = report.error_message() {
        dialogs::show_error(app.mtm, &message);
    }
}

/// 新建文档：输入名称（默认“未命名”）→ 核心写入初始内容 → 展开吊栏，新文件成为最新。
/// 输入：扩展名。取消则只展开吊栏；成功后打开新文件的编辑窗口（原版行为）。
pub fn create_document(app: &mut App, ext: &str) {
    actions::hide_shelf(app);
    let title = new_document_dialog_title(ext);
    let ext = ext.to_string();
    dialogs::modal_flow(
        app,
        move |mtm| dialogs::prompt_text(mtm, &title, DEFAULT_NEW_DOCUMENT_NAME),
        move |app, answer| match answer {
            Some(input) => match app.assistant.create_document(&input, &ext) {
                Ok(name) => {
                    actions::show_shelf(app);
                    crate::editor::open_file(app, &name);
                }
                Err(error) => dialogs::show_error(app.mtm, &error.to_string()),
            },
            None => actions::show_shelf(app),
        },
    );
}

/// 菜单动作“导入文件…”（右键菜单、主菜单 ⌘O、吊栏“＋”菜单共用）：多选导入面板，提示“文件会复制到 AgentAssistant，原文件保留。”。
pub fn choose_files(app: &mut App) {
    actions::hide_shelf(app);
    dialogs::modal_flow(app, run_open_panel, |app, chosen| match chosen {
        Some(paths) => import_paths(app, &paths),
        None => actions::show_shelf(app),
    });
}

/// 导入面板（模态）。输出：用户选择的路径；取消为 `None`。
fn run_open_panel(mtm: MainThreadMarker) -> Option<Vec<PathBuf>> {
    #[allow(deprecated)] // `activate()` 需要 macOS 14，最低支持 13
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setAllowsMultipleSelection(true);
    panel.setCanChooseDirectories(false);
    let extensions: Vec<Retained<NSString>> = SUPPORTED_EXTENSIONS
        .iter()
        .map(|ext| NSString::from_str(ext))
        .collect();
    let allowed = NSArray::from_retained_slice(&extensions);
    #[allow(deprecated)] // 用扩展名限定类型，免去 UTType 绑定
    panel.setAllowedFileTypes(Some(&allowed));
    panel.setMessage(Some(&NSString::from_str(
        "文件会复制到 AgentAssistant，原文件保留。",
    )));
    (panel.runModal() == NSModalResponseOK).then(|| {
        panel
            .URLs()
            .iter()
            .filter_map(|url| url.path().map(|p| PathBuf::from(p.to_string())))
            .collect()
    })
}

/// 导入一批本地文件：展开吊栏，错误合并显示。
pub fn import_paths(app: &mut App, paths: &[PathBuf]) {
    let report = app.assistant.import_files(paths);
    finish(app, &report, true);
}

/// ⌘V 粘贴：读取通用剪贴板。
pub fn paste_action(app: &mut App) {
    receive_pasteboard(app, &NSPasteboard::generalPasteboard());
}

/// 粘贴与拖入共用入口：读取给定剪贴板的内容，交核心按优先级添加；成功后展开吊栏。
pub fn receive_pasteboard(app: &mut App, pasteboard: &NSPasteboard) {
    let content = read_content(pasteboard, app.mtm);
    let had_files = !content.file_paths.is_empty();
    let report = app.assistant.paste(content);
    finish(app, &report, had_files || !report.added.is_empty());
}

/// 把剪贴板整理成核心的内容快照：文件 URL、PNG、（无 PNG 时）转成 PNG 的 TIFF、文字。
fn read_content(pasteboard: &NSPasteboard, mtm: MainThreadMarker) -> PasteContent {
    let mut file_paths = Vec::new();
    if let Some(items) = pasteboard.pasteboardItems() {
        for item in items.iter() {
            let url = unsafe { item.stringForType(NSPasteboardTypeFileURL) }
                .and_then(|s| NSURL::URLWithString(&s))
                .filter(|url| url.isFileURL());
            if let Some(path) = url.and_then(|url| url.path()) {
                file_paths.push(PathBuf::from(path.to_string()));
            }
        }
    }
    let png = unsafe { pasteboard.dataForType(NSPasteboardTypePNG) }.map(|d| d.to_vec());
    let tiff_as_png = if png.is_none() {
        unsafe { pasteboard.dataForType(NSPasteboardTypeTIFF) }.and_then(|tiff| {
            let rep = NSBitmapImageRep::initWithData(mtm.alloc(), &tiff)?;
            let png = unsafe {
                rep.representationUsingType_properties(
                    NSBitmapImageFileType::PNG,
                    &NSDictionary::new(),
                )
            }?;
            Some(png.to_vec())
        })
    } else {
        None
    };
    let text = unsafe { pasteboard.stringForType(NSPasteboardTypeString) }.map(|s| s.to_string());
    PasteContent {
        file_paths,
        png,
        tiff_as_png,
        text,
    }
}

/// 应用委托 `applicationShouldTerminate:` 的决策。输出：系统要求的答复。
///
/// 取得 App 就按退出检查：允许 → `TerminateNow`，否则 `TerminateCancel`。
/// App 正被占用（重入）时绝不直接放行（否则未保存的改动会随退出丢失）：答复 `TerminateLater`，
/// 并登记延后任务，借用释放后重新检查，再用 `replyToApplicationShouldTerminate` 给出最终答复。
/// App 已卸载（没有任何东西需要保护）时放行。
pub fn terminate_reply() -> NSApplicationTerminateReply {
    match with_app(actions::check_quit) {
        Some(QuitCheck::Allowed) => NSApplicationTerminateReply::TerminateNow,
        Some(QuitCheck::SleepBusy | QuitCheck::SaveFailed) => {
            NSApplicationTerminateReply::TerminateCancel
        }
        None if crate::app::app_busy() => {
            if !TERMINATE_PENDING.get() {
                TERMINATE_PENDING.set(true);
                schedule_terminate_retry();
            }
            NSApplicationTerminateReply::TerminateLater
        }
        None => NSApplicationTerminateReply::TerminateNow,
    }
}

/// 重新检查被延后的退出询问。输出：`Some(是否允许退出)` 为已有结论（并清除待决标记），
/// `None` 为没有待决询问，或 App 仍被占用、需继续等待。不发送答复（由调用方决定，e2e 借此观测结论）。
pub fn retry_pending_terminate() -> Option<bool> {
    if !TERMINATE_PENDING.get() {
        return None;
    }
    let verdict = match with_app(actions::check_quit) {
        Some(check) => check == QuitCheck::Allowed,
        None if crate::app::app_busy() => return None,
        None => true,
    };
    TERMINATE_PENDING.set(false);
    Some(verdict)
}

/// 登记延后任务：借用释放后重新检查，有结论就答复系统；仍被占用则继续等下个周期。
fn schedule_terminate_retry() {
    crate::app::defer(|| match retry_pending_terminate() {
        Some(allowed) => {
            if let Some(mtm) = MainThreadMarker::new() {
                NSApplication::sharedApplication(mtm).replyToApplicationShouldTerminate(allowed);
            }
        }
        None if TERMINATE_PENDING.get() => schedule_terminate_retry(),
        None => {}
    });
}

/// 系统“用此应用打开”：把文件排进队列，由事件泵导入。
pub fn queue_open_files(paths: Vec<PathBuf>) {
    PENDING_OPEN.with(|q| q.borrow_mut().extend(paths));
}

/// 事件泵钩子：导入排队的“用此应用打开”文件。
pub fn tick(app: &mut App) {
    let paths = PENDING_OPEN.with(|q| std::mem::take(&mut *q.borrow_mut()));
    if !paths.is_empty() {
        import_paths(app, &paths);
    }
}
