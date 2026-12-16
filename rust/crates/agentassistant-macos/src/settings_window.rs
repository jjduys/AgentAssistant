//! 设置窗口（任务单 08）：三个快捷键录入器、触发角下拉、保留天数下拉、记录复选框、恢复默认/取消/保存。
//!
//! 规则都在核心：保存时交给 `Assistant::apply_settings`（重复、试注册、写盘、触发角/保留天数/记录开关生效），
//! 这里只做窗口、录入器、窗口期间的全局快捷键暂停与恢复：
//! - 打开：收起吊栏、暂停全局快捷键（让录入器能收到当前的全局快捷键）、触发角阻止“设置窗口可见”；
//! - 关闭（保存成功、取消、点关闭按钮）：恢复快捷键（按保存后的设置重新注册）、解除阻止、重建菜单。
//!
//! 窗口关闭由事件泵钩子 [`tick`] 兜底发现（不依赖窗口代理，避免在 `with_app` 占用期间丢事件）。
//! 点击保存/取消走按钮目标，经 `with_app` 进入；e2e 必须在 `e.app` 闭包外点击按钮。

use std::cell::{Cell, RefCell};

use agentassistant_core::settings::{
    retention_options, AppSettings, KeyboardShortcut, MOD_COMMAND, MOD_CONTROL, MOD_OPTION,
    MOD_SHIFT,
};
use agentassistant_core::shelf_policy::TriggerCorner;
use agentassistant_core::store::CLIPBOARD_HISTORY_FILE_NAME;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSBackingStoreType, NSBeep, NSBezelStyle, NSButton, NSColor,
    NSControlStateValueOff, NSControlStateValueOn, NSEvent, NSEventModifierFlags, NSFont,
    NSPopUpButton, NSTextField, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{NSArray, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};

use crate::app::{actions, with_app, App};
use crate::trigger::TriggerBlock;

/// 窗口内容尺寸（点）。
const WINDOW_SIZE: (f64, f64) = (520.0, 420.0);
/// 窗口标题。
const WINDOW_TITLE: &str = "AgentAssistant 设置";
/// 录入中点保存的提示。
const RECORDING_MESSAGE: &str = "请先完成快捷键录入，或按 Esc 取消录入。";
/// Esc 的键码。
const KEY_ESCAPE: u32 = 53;

// ───────────────────────────── 快捷键录入器 ─────────────────────────────

/// [`ShortcutRecorder`] 的实例变量。
pub struct RecorderIvars {
    shortcut: RefCell<KeyboardShortcut>,
    recording: Cell<bool>,
}

define_class!(
    /// 快捷键录入按钮：点击进入录入，按组合键记录；Esc 取消；无效组合发提示音；失去焦点退出录入。
    #[unsafe(super(NSButton))]
    #[thread_kind = MainThreadOnly]
    #[name = "AgentAssistantRSShortcutRecorder"]
    #[ivars = RecorderIvars]
    pub struct ShortcutRecorder;

    impl ShortcutRecorder {
        #[unsafe(method(startRecording:))]
        fn start_recording(&self, _sender: Option<&AnyObject>) {
            self.begin_recording();
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        #[unsafe(method(resignFirstResponder))]
        fn resign_first_responder(&self) -> bool {
            self.end_recording();
            unsafe { msg_send![super(self), resignFirstResponder] }
        }

        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &NSEvent) -> Bool {
            let is_responder = self
                .window()
                .and_then(|w| w.firstResponder())
                .is_some_and(|r| std::ptr::addr_eq(Retained::as_ptr(&r), self as *const Self));
            if self.is_recording() && is_responder {
                self.handle_event(event);
                return Bool::YES;
            }
            unsafe { msg_send![super(self), performKeyEquivalent: event] }
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            if self.is_recording() {
                self.handle_event(event);
            } else {
                let _: () = unsafe { msg_send![super(self), keyDown: event] };
            }
        }
    }

    unsafe impl NSObjectProtocol for ShortcutRecorder {}
);

impl ShortcutRecorder {
    fn new(mtm: MainThreadMarker, frame: NSRect, shortcut: KeyboardShortcut) -> Retained<Self> {
        let title = NSString::from_str(&shortcut.display());
        let this = mtm.alloc::<Self>().set_ivars(RecorderIvars {
            shortcut: RefCell::new(shortcut),
            recording: Cell::new(false),
        });
        let recorder: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        recorder.setTitle(&title);
        recorder.setBezelStyle(NSBezelStyle::Push);
        // SAFETY: 目标是自身，实现了 `startRecording:`；控件只弱引用目标。
        unsafe {
            recorder.setTarget(Some(&recorder));
            recorder.setAction(Some(sel!(startRecording:)));
        }
        recorder.setToolTip(Some(&NSString::from_str(
            "点击后按组合键；至少包含 Control、Option 或 Command。Esc 取消。",
        )));
        recorder
    }

    /// 当前快捷键。
    pub fn shortcut(&self) -> KeyboardShortcut {
        self.ivars().shortcut.borrow().clone()
    }

    /// 设置快捷键（同时退出录入、刷新标题）。
    pub fn set_shortcut(&self, shortcut: KeyboardShortcut) {
        self.setTitle(&NSString::from_str(&shortcut.display()));
        *self.ivars().shortcut.borrow_mut() = shortcut;
        self.ivars().recording.set(false);
    }

    /// 是否正在录入。
    pub fn is_recording(&self) -> bool {
        self.ivars().recording.get()
    }

    /// 进入录入（点击效果）：先结束同一窗口里其他录入器的录入，标题改为提示，
    /// 并成为窗口的第一响应者以接收按键；拿不到第一响应者则不进入录入。
    pub fn begin_recording(&self) {
        if let Some(content) = self.window().and_then(|w| w.contentView()) {
            for view in content.subviews().iter() {
                if let Some(other) = view.downcast_ref::<ShortcutRecorder>() {
                    if !std::ptr::eq(other, self) {
                        other.end_recording();
                    }
                }
            }
        }
        self.ivars().recording.set(true);
        self.setTitle(&NSString::from_str("请按快捷键…"));
        let focused = self
            .window()
            .is_some_and(|window| window.makeFirstResponder(Some(self)));
        if !focused {
            self.end_recording();
        }
    }

    /// 是否是其窗口当前的第一响应者。
    fn is_first_responder(&self) -> bool {
        self.window()
            .and_then(|w| w.firstResponder())
            .is_some_and(|r| std::ptr::addr_eq(Retained::as_ptr(&r), self as *const Self))
    }

    /// 录入标志在、却已不是第一响应者（失焦未通知到位）时结束录入。
    fn end_recording_if_unfocused(&self) {
        if self.is_recording() && !self.is_first_responder() {
            self.end_recording();
        }
    }

    #[cfg(feature = "e2e")]
    /// e2e 用：只置录入标志，不取得焦点，制造“状态与焦点不一致”。
    #[allow(dead_code)]
    pub fn force_recording_flag_for_e2e(&self) {
        self.ivars().recording.set(true);
    }

    /// 退出录入并还原标题。
    fn end_recording(&self) {
        self.ivars().recording.set(false);
        let title = self.ivars().shortcut.borrow().display();
        self.setTitle(&NSString::from_str(&title));
    }

    /// 处理一次按键（录入中）。输入：虚拟键码、修饰键、该键不带修饰时的字符。
    /// Esc 取消录入；组合有效则记录，无效发提示音。
    pub fn handle_key(&self, key_code: u32, flags: NSEventModifierFlags, characters: Option<&str>) {
        if !self.is_recording() {
            return;
        }
        if key_code == KEY_ESCAPE {
            self.end_recording();
            return;
        }
        match KeyboardShortcut::capture(key_code, carbon_modifiers(flags), characters) {
            Some(shortcut) => self.set_shortcut(shortcut),
            None => NSBeep(),
        }
    }

    /// 处理按键事件（键盘事件路径与 e2e 构造的事件共用）。
    pub fn handle_event(&self, event: &NSEvent) {
        let characters = event
            .charactersByApplyingModifiers(NSEventModifierFlags::empty())
            .or_else(|| event.charactersIgnoringModifiers())
            .map(|s| s.to_string());
        self.handle_key(
            u32::from(event.keyCode()),
            event.modifierFlags(),
            characters.as_deref(),
        );
    }
}

/// AppKit 修饰键 → Carbon 修饰位。
fn carbon_modifiers(flags: NSEventModifierFlags) -> u32 {
    let mut bits = 0;
    for (flag, carbon) in [
        (NSEventModifierFlags::Control, MOD_CONTROL),
        (NSEventModifierFlags::Option, MOD_OPTION),
        (NSEventModifierFlags::Shift, MOD_SHIFT),
        (NSEventModifierFlags::Command, MOD_COMMAND),
    ] {
        if flags.contains(flag) {
            bits |= carbon;
        }
    }
    bits
}

// ───────────────────────────── 按钮目标 ─────────────────────────────

define_class!(
    /// 恢复默认 / 取消 / 保存三个按钮的点击目标。
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "AgentAssistantRSSettingsTarget"]
    struct SettingsTarget;

    impl SettingsTarget {
        #[unsafe(method(resetClicked:))]
        fn reset_clicked(&self, _sender: Option<&AnyObject>) {
            with_app(on_reset);
        }

        #[unsafe(method(cancelClicked:))]
        fn cancel_clicked(&self, _sender: Option<&AnyObject>) {
            with_app(close);
        }

        #[unsafe(method(saveClicked:))]
        fn save_clicked(&self, _sender: Option<&AnyObject>) {
            with_app(on_save);
        }
    }

    unsafe impl NSObjectProtocol for SettingsTarget {}
);

// ───────────────────────────── 窗口 ─────────────────────────────

/// 窗口里的全部控件（e2e 取用以驱动与断言；克隆只增加引用计数）。
#[derive(Clone)]
pub struct Controls {
    /// 依次为：展开/收起吊栏、打开最近访问文件、打开剪贴板历史。
    pub recorders: [Retained<ShortcutRecorder>; 3],
    pub corner: Retained<NSPopUpButton>,
    pub retention: Retained<NSPopUpButton>,
    pub records: Retained<NSButton>,
    pub message: Retained<NSTextField>,
    pub reset: Retained<NSButton>,
    pub cancel: Retained<NSButton>,
    pub save: Retained<NSButton>,
}

struct Open {
    window: Retained<NSWindow>,
    controls: Controls,
    _target: Retained<SettingsTarget>,
}

/// 设置窗口的外壳状态。
#[derive(Default)]
pub struct SettingsWindow {
    open: Option<Open>,
    /// 刚关闭的窗口：留到下个事件泵周期再释放，避免在按钮自己的动作里销毁按钮。
    closed: Option<Open>,
}

impl SettingsWindow {
    /// 设置窗口是否打开。
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// 窗口（e2e 断言可见性、标题、尺寸用）。
    pub fn window(&self) -> Option<Retained<NSWindow>> {
        self.open.as_ref().map(|o| o.window.clone())
    }

    /// 全部控件（e2e 用）。
    pub fn controls(&self) -> Option<Controls> {
        self.open.as_ref().map(|o| o.controls.clone())
    }
}

/// 动作：打开设置窗口（右键菜单“设置…”）。已打开则置前。
pub fn open(app: &mut App) {
    actions::hide_shelf(app);
    activate_app(app.mtm);
    if let Some(open) = &app.settings_window.open {
        open.window.makeKeyAndOrderFront(None);
        return;
    }
    // 让录入器能收到当前的全局快捷键；关闭后按设置重新注册。
    app.hotkeys.suspend();
    app.trigger.set_block(TriggerBlock::Settings, true);
    let target: Retained<SettingsTarget> =
        unsafe { msg_send![app.mtm.alloc::<SettingsTarget>(), init] };
    let (window, controls) = build(app.mtm, app.assistant.settings(), &target);
    window.makeKeyAndOrderFront(None);
    app.settings_window.open = Some(Open {
        window,
        controls,
        _target: target,
    });
}

#[allow(deprecated)] // `activate()` 需要 macOS 14，最低支持 13
fn activate_app(mtm: MainThreadMarker) {
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
}

/// 事件泵钩子：释放上个周期关闭的窗口；窗口被用户点关闭按钮关掉时补做收尾。
pub fn tick(app: &mut App) {
    app.settings_window.closed = None;
    let gone = app
        .settings_window
        .open
        .as_ref()
        .is_some_and(|o| !o.window.isVisible());
    if gone {
        close(app);
    }
}

/// 关闭窗口并收尾：恢复全局快捷键（按当前设置）、解除触发角阻止、重建菜单。
fn close(app: &mut App) {
    let Some(open) = app.settings_window.open.take() else {
        return;
    };
    open.window.close();
    app.settings_window.closed = Some(open);
    app.trigger.set_block(TriggerBlock::Settings, false);
    app.reload_hotkeys();
}

fn set_message(controls: &Controls, text: &str) {
    controls.message.setStringValue(&NSString::from_str(text));
}

/// 恢复默认：只改窗口里的控件，不保存。
fn on_reset(app: &mut App) {
    let Some(controls) = app.settings_window.controls() else {
        return;
    };
    let defaults = AppSettings::default();
    controls.recorders[0].set_shortcut(defaults.shelf_shortcut);
    controls.recorders[1].set_shortcut(defaults.latest_shortcut);
    controls.recorders[2].set_shortcut(defaults.clipboard_shortcut);
    controls.corner.selectItemAtIndex(0);
    fill_retention(&controls.retention, defaults.clipboard_retention_days);
    controls.records.setState(NSControlStateValueOn);
    set_message(&controls, "");
}

/// 保存：录入中拒绝；其余校验与生效交给核心，失败把文案显示在窗口里并保持打开。
fn on_save(app: &mut App) {
    let Some(controls) = app.settings_window.controls() else {
        return;
    };
    for recorder in &controls.recorders {
        recorder.end_recording_if_unfocused();
    }
    if controls.recorders.iter().any(|r| r.is_recording()) {
        set_message(&controls, RECORDING_MESSAGE);
        return;
    }
    let value = AppSettings {
        shelf_shortcut: controls.recorders[0].shortcut(),
        latest_shortcut: controls.recorders[1].shortcut(),
        trigger_corner: TriggerCorner::ALL[controls.corner.indexOfSelectedItem().max(0) as usize],
        clipboard_shortcut: controls.recorders[2].shortcut(),
        records_clipboard: controls.records.state() == NSControlStateValueOn,
        clipboard_retention_days: controls.retention.selectedTag().max(1) as u32,
    };
    match app.assistant.apply_settings(value) {
        Ok(history_rewritten) => {
            if history_rewritten {
                crate::clipboard_monitor::after_write(app);
            }
            close(app);
        }
        Err(error) => set_message(&controls, &error.to_string()),
    }
}

/// 填充保留天数下拉：候选并入当前值，选中当前值。
fn fill_retention(popup: &NSPopUpButton, days: u32) {
    popup.removeAllItems();
    for value in retention_options(days) {
        popup.addItemWithTitle(&NSString::from_str(&format!("{value} 天")));
        if let Some(item) = popup.lastItem() {
            item.setTag(value as isize);
        }
    }
    popup.selectItemWithTag(days as isize);
}

fn make_button(
    mtm: MainThreadMarker,
    title: &str,
    target: &SettingsTarget,
    action: objc2::runtime::Sel,
    frame: NSRect,
) -> Retained<NSButton> {
    // SAFETY: 目标实现了对应动作；按钮只弱引用目标，目标由 `Open` 持有。
    let button = unsafe {
        NSButton::buttonWithTitle_target_action(
            &NSString::from_str(title),
            Some(target),
            Some(action),
            mtm,
        )
    };
    button.setFrame(frame);
    button
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}

/// 构造窗口与全部控件。输入：当前设置与按钮目标。窗口为 520×420，控件按原版顺序自上而下排列。
fn build(
    mtm: MainThreadMarker,
    settings: &AppSettings,
    target: &SettingsTarget,
) -> (Retained<NSWindow>, Controls) {
    let (width, height) = WINDOW_SIZE;
    // SAFETY: 参数均为有效值；窗口由 Retained 持有。
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            mtm.alloc::<NSWindow>(),
            rect(0.0, 0.0, width, height),
            NSWindowStyleMask::Titled | NSWindowStyleMask::Closable,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    // SAFETY: 窗口由 Retained 持有，关闭时不应被 AppKit 额外释放。
    unsafe { window.setReleasedWhenClosed(false) };
    window.setTitle(&NSString::from_str(WINDOW_TITLE));
    window.center();
    let content = window.contentView().expect("窗口应有内容视图");

    // 行：标签 180 宽 + 间隔 12 + 控件 230 宽，行距 38，自上而下。
    let row_frame = |index: usize, h: f64| {
        let top = 24.0 + 38.0 * index as f64;
        (
            rect(24.0, height - top - h, 180.0, h),
            rect(216.0, height - top - h, 230.0, h),
        )
    };
    let add_label = |index: usize, title: &str| {
        let (label_frame, _) = row_frame(index, 22.0);
        let label = NSTextField::labelWithString(&NSString::from_str(title), mtm);
        label.setFrame(rect(
            label_frame.origin.x,
            label_frame.origin.y - 2.0,
            180.0,
            20.0,
        ));
        content.addSubview(&label);
    };

    let recorder_at = |index: usize, shortcut: &KeyboardShortcut| {
        let (_, control) = row_frame(index, 26.0);
        let recorder = ShortcutRecorder::new(mtm, control, shortcut.clone());
        content.addSubview(&recorder);
        recorder
    };
    let popup_at = |index: usize| {
        let (_, control) = row_frame(index, 26.0);
        let popup =
            NSPopUpButton::initWithFrame_pullsDown(mtm.alloc::<NSPopUpButton>(), control, false);
        content.addSubview(&popup);
        popup
    };

    add_label(0, "展开 / 收起吊栏");
    let shelf = recorder_at(0, &settings.shelf_shortcut);
    add_label(1, "打开最近访问文件");
    let latest = recorder_at(1, &settings.latest_shortcut);
    add_label(2, "鼠标触发位置");
    let corner = popup_at(2);
    let titles: Vec<Retained<NSString>> = TriggerCorner::ALL
        .iter()
        .map(|c| NSString::from_str(c.title()))
        .collect();
    corner.addItemsWithTitles(&NSArray::from_retained_slice(&titles));
    let corner_index = TriggerCorner::ALL
        .iter()
        .position(|c| *c == settings.trigger_corner)
        .unwrap_or(0);
    corner.selectItemAtIndex(corner_index as isize);
    add_label(3, "打开剪贴板历史");
    let clipboard = recorder_at(3, &settings.clipboard_shortcut);
    add_label(4, "剪贴板历史保留");
    let retention = popup_at(4);
    fill_retention(&retention, settings.clipboard_retention_days);
    add_label(5, "剪贴板记录");
    let records = {
        let (_, control) = row_frame(5, 22.0);
        // SAFETY: 复选框不需要目标与动作。
        let check = unsafe {
            NSButton::checkboxWithTitle_target_action(
                &NSString::from_str("记录复制的文字（不含文件）"),
                None,
                None,
                mtm,
            )
        };
        check.setFrame(control);
        check.setState(if settings.records_clipboard {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        content.addSubview(&check);
        check
    };

    // 说明文字（自动换行）。
    let hint = NSTextField::wrappingLabelWithString(
        &NSString::from_str(&format!(
            "点击快捷键后按新的组合键，Esc 取消录入。设置窗口打开时，全局快捷键暂停。鼠标进入所选屏幕角落的 32 × 32 点区域时展开吊栏。剪贴板历史保存在“{CLIPBOARD_HISTORY_FILE_NAME}”，超期自动删除，最多保留最新 100 条。"
        )),
        mtm,
    );
    hint.setFont(Some(&NSFont::systemFontOfSize(12.0)));
    hint.setTextColor(Some(&NSColor::secondaryLabelColor()));
    hint.setFrame(rect(24.0, height - 262.0 - 56.0, width - 48.0, 56.0));
    content.addSubview(&hint);

    // 错误提示（红色，初始为空）。
    let message = NSTextField::wrappingLabelWithString(&NSString::from_str(""), mtm);
    message.setFont(Some(&NSFont::systemFontOfSize(12.0)));
    message.setTextColor(Some(&NSColor::systemRedColor()));
    message.setFrame(rect(24.0, height - 324.0 - 34.0, width - 48.0, 34.0));
    content.addSubview(&message);

    // 按钮：恢复默认、取消、保存（回车）。
    let reset = make_button(
        mtm,
        "恢复默认",
        target,
        sel!(resetClicked:),
        rect(24.0, 16.0, 92.0, 30.0),
    );
    let cancel = make_button(
        mtm,
        "取消",
        target,
        sel!(cancelClicked:),
        rect(128.0, 16.0, 80.0, 30.0),
    );
    let save = make_button(
        mtm,
        "保存",
        target,
        sel!(saveClicked:),
        rect(220.0, 16.0, 80.0, 30.0),
    );
    save.setKeyEquivalent(&NSString::from_str("\r"));
    for button in [&reset, &cancel, &save] {
        content.addSubview(button);
    }

    let controls = Controls {
        recorders: [shelf, latest, clipboard],
        corner,
        retention,
        records,
        message,
        reset,
        cancel,
        save,
    };
    (window, controls)
}
