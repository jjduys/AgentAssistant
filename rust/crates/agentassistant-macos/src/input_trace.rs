//! 输入诊断追踪（默认关闭）：启动参数 `--trace-input <日志文件>` 时，把与文字输入相关的事件
//! 连同时间戳逐行写进调用者给的文件（只写这一个文件，不写别处），供真机排查输入法问题。
//!
//! 记录的事件：
//! - 编辑窗口文本视图的输入法调用：`setMarkedText`（拼音）、`insertText`（上屏）、`unmarkText`、
//!   `setString`（整体替换，例如热重载）、`keyDown`、成为 / 放弃第一响应者；
//! - 输入上下文：`handleEvent`（按键交给输入法及其返回）、`discardMarkedText`、`activate` / `deactivate`；
//! - 窗口成为 / 不再是 key、应用激活 / 失活、当前输入源切换；
//! - 每个事件泵周期轮询到的变化：key 窗口、其第一响应者、各编辑窗口是否在组字、是否有未保存改动；
//! - 外壳的周期性 / 事件性动作（调用点各自用 [`trace`] 记录）：防抖保存、热重载、组字顺延、
//!   `textDidChange`（含 App 被占用而未处理）、吊栏展开 / 收起 / 刷新、永不睡眠同步、剪贴板写入、
//!   菜单重建、应用激活、本地按键监视等。
//!
//! 关闭时（默认）[`trace`] 只做一次线程局部判断，不格式化、不写文件；文本视图不做任何改动。
//! 开启时文本视图与其输入上下文被换成只多记日志的同名子类（`object_setClass`，不加实例变量）。

use std::cell::{Cell, RefCell};
use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::ptr::NonNull;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, ClassType, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSApplicationDidBecomeActiveNotification,
    NSApplicationDidResignActiveNotification, NSEvent, NSTextInputClient, NSTextInputContext,
    NSTextInputContextKeyboardSelectionDidChangeNotification, NSTextView, NSWindow,
    NSWindowDidBecomeKeyNotification, NSWindowDidResignKeyNotification,
};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSRange, NSString};

/// 已开启的追踪：日志文件、起点与通知观察者。
struct Tracer {
    file: File,
    start: Instant,
    observers: Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
    /// 上次轮询到的状态（只在变化时记录）。
    last_poll: String,
}

thread_local! {
    static TRACER: RefCell<Option<Tracer>> = const { RefCell::new(None) };
    static ON: Cell<bool> = const { Cell::new(false) };
}

/// 追踪是否已开启。
pub fn enabled() -> bool {
    ON.with(Cell::get)
}

/// 记一行：`本地时间 +相对秒数 事件 详情`。关闭时立即返回。
/// 输入：事件名（短词）与详情；详情用闭包延迟生成，关闭时不格式化。
pub fn trace(kind: &str, detail: impl FnOnce() -> String) {
    if !enabled() {
        return;
    }
    // 一个事件一行：详情里的换行转义。
    let detail = detail().replace('\n', "\\n");
    TRACER.with(|cell| {
        // 回调里再记日志（重入）时借不到就丢弃这一行，不阻塞输入。
        let Ok(mut guard) = cell.try_borrow_mut() else {
            return;
        };
        if let Some(t) = guard.as_mut() {
            let line = format!(
                "{} +{:.3}s {kind} {detail}\n",
                local_time(),
                t.start.elapsed().as_secs_f64()
            );
            let _ = t.file.write_all(line.as_bytes());
        }
    });
}

/// 本地时间 `HH:MM:SS.mmm`。
fn local_time() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let secs = now.as_secs() as libc::time_t;
    // SAFETY: tm 为纯数据结构，localtime_r 只写入它。
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&secs, &mut tm) };
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec,
        now.subsec_millis()
    )
}

/// 开启追踪：创建（覆盖）日志文件、写表头、订阅窗口 key 与应用激活、输入源切换通知。
/// 输入：日志文件路径（调用者给定）。输出：失败时的中文原因。
pub fn enable(path: &Path) -> Result<(), String> {
    let file =
        File::create(path).map_err(|e| format!("无法创建追踪日志 {}：{e}", path.display()))?;
    TRACER.with(|cell| {
        *cell.borrow_mut() = Some(Tracer {
            file,
            start: Instant::now(),
            observers: Vec::new(),
            last_poll: String::new(),
        })
    });
    ON.with(|on| on.set(true));
    trace("start", || {
        format!(
            "AgentAssistantRS 输入追踪 pid={} 版本={}",
            std::process::id(),
            env!("CARGO_PKG_VERSION")
        )
    });
    let observers = observe_notifications();
    TRACER.with(|cell| {
        if let Some(t) = cell.borrow_mut().as_mut() {
            t.observers = observers;
        }
    });
    Ok(())
}

/// 关闭追踪（e2e 用）：注销观察者、关闭文件。已换类的文本视图继续只多记日志（此时即不记）。
pub fn disable() {
    ON.with(|on| on.set(false));
    if let Some(t) = TRACER.with(|cell| cell.borrow_mut().take()) {
        let center = NSNotificationCenter::defaultCenter();
        for observer in &t.observers {
            // SAFETY: observer 由同一通知中心返回，只注销一次。
            unsafe { center.removeObserver(observer.as_ref()) };
        }
    }
}

fn observe_notifications() -> Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>> {
    let center = NSNotificationCenter::defaultCenter();
    let mut out = Vec::new();
    // SAFETY: 通知名均为 AppKit 导出常量；回调只在主线程读取对象并记日志。
    let names = unsafe {
        [
            (NSWindowDidBecomeKeyNotification, "window.become-key"),
            (NSWindowDidResignKeyNotification, "window.resign-key"),
            (NSApplicationDidBecomeActiveNotification, "app.activate"),
            (NSApplicationDidResignActiveNotification, "app.deactivate"),
            (
                NSTextInputContextKeyboardSelectionDidChangeNotification,
                "input-source.change",
            ),
        ]
    };
    for (name, kind) in names {
        let block = RcBlock::new(move |note: NonNull<NSNotification>| {
            // SAFETY: 通知回调期间 note 有效。
            let object = unsafe { note.as_ref() }.object();
            trace(kind, || describe(object.as_deref()));
        });
        // SAFETY: 同上。
        out.push(unsafe {
            center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block)
        });
    }
    out
}

/// 对象的简短描述：窗口给出类名与标题，其他给出类名。
fn describe(object: Option<&AnyObject>) -> String {
    let Some(object) = object else {
        return "-".into();
    };
    let class = object.class().name().to_string_lossy().into_owned();
    match object.downcast_ref::<NSWindow>() {
        Some(window) => format!("{class}「{}」", window.title()),
        None => class,
    }
}

/// 把编辑窗口的文本视图及其输入上下文换成只多记日志的子类（追踪开启时由编辑窗口构造调用）。
/// 类不是预期的 `NSTextView` / `NSTextInputContext`（例如被系统换成私有子类）时不换，记一行说明。
pub fn attach_text_view(view: &NSTextView) {
    if !enabled() {
        return;
    }
    swap_class(view, NSTextView::class(), TracingTextView::class());
    if let Some(context) = view.inputContext() {
        swap_class(
            &context,
            NSTextInputContext::class(),
            TracingInputContext::class(),
        );
    }
}

fn swap_class(object: &AnyObject, expected: &AnyClass, tracing: &AnyClass) {
    let actual = object.class();
    if actual != expected {
        trace("trace.attach-skip", || {
            format!(
                "{} 不是 {}",
                actual.name().to_string_lossy(),
                expected.name().to_string_lossy()
            )
        });
        return;
    }
    // SAFETY: tracing 是 expected 的直接子类，不加实例变量，只覆写同签名方法并调用父类实现。
    unsafe { AnyObject::set_class(object, tracing) };
}

/// 事件泵周期轮询（追踪开启时由编辑器事件泵调用）：key 窗口、其第一响应者、应用是否激活、
/// 当前输入源与各编辑窗口的组字 / 未保存状态；与上次不同才记录。输入：各编辑窗口（文件名、文本视图、是否有未保存改动）。
pub fn poll<'a>(
    mtm: MainThreadMarker,
    editors: impl Iterator<Item = (&'a str, Option<&'a NSTextView>, bool)>,
) {
    if !enabled() {
        return;
    }
    let nsapp = NSApplication::sharedApplication(mtm);
    let key = nsapp.keyWindow();
    let responder = key
        .as_ref()
        .and_then(|w| w.firstResponder())
        .map(|r| r.class().name().to_string_lossy().into_owned())
        .unwrap_or_else(|| "-".into());
    let source = NSTextInputContext::currentInputContext(mtm)
        .and_then(|c| c.selectedKeyboardInputSource())
        .map(|s| s.to_string())
        .unwrap_or_else(|| "-".into());
    let mut state = format!(
        "active={} key={} responder={responder} source={source}",
        nsapp.isActive(),
        describe(key.as_deref().map(|w| -> &AnyObject { w }))
    );
    let mut editors: Vec<_> = editors.collect();
    editors.sort_by_key(|(name, _, _)| *name);
    for (name, view, dirty) in editors {
        let marked = view.is_some_and(|v| v.hasMarkedText());
        state.push_str(&format!(" [{name} marked={marked} dirty={dirty}]"));
    }
    let changed = TRACER.with(|cell| {
        let mut guard = cell.borrow_mut();
        let t = guard.as_mut()?;
        (t.last_poll != state).then(|| t.last_poll = state.clone())
    });
    if changed.is_some() {
        trace("poll", || state);
    }
}

/// 输入法传来的字符串（NSString 或 NSAttributedString）的文字。
fn text_of(string: &AnyObject) -> String {
    if let Some(s) = string.downcast_ref::<NSString>() {
        return s.to_string();
    }
    // SAFETY: 不是 NSString 时输入法给的是 NSAttributedString，`string` 返回其文字。
    let s: Retained<NSString> = unsafe { msg_send![string, string] };
    s.to_string()
}

fn range(r: NSRange) -> String {
    format!("({},{})", r.location as isize, r.length as isize)
}

fn view_state(view: &NSTextView) -> String {
    format!(
        "len={} sel={} marked={}",
        view.string().length(),
        range(view.selectedRange()),
        view.hasMarkedText()
    )
}

define_class!(
    /// 追踪用文本视图：只在调用父类实现前后各记一行。
    #[unsafe(super(NSTextView))]
    #[thread_kind = MainThreadOnly]
    #[name = "AgentAssistantRSTracingTextView"]
    struct TracingTextView;

    impl TracingTextView {
        #[unsafe(method(setMarkedText:selectedRange:replacementRange:))]
        fn set_marked_text(&self, string: &AnyObject, selected: NSRange, replacement: NSRange) {
            trace("ime.setMarkedText", || {
                format!("{:?} sel={} repl={} before: {}", text_of(string), range(selected), range(replacement), view_state(self))
            });
            // SAFETY: 调用父类同名方法，参数原样传递。
            let _: () = unsafe {
                msg_send![super(self), setMarkedText: string, selectedRange: selected, replacementRange: replacement]
            };
            trace("ime.setMarkedText.done", || view_state(self));
        }

        #[unsafe(method(insertText:replacementRange:))]
        fn insert_text(&self, string: &AnyObject, replacement: NSRange) {
            trace("ime.insertText", || {
                format!("{:?} repl={} before: {}", text_of(string), range(replacement), view_state(self))
            });
            // SAFETY: 同上。
            let _: () = unsafe { msg_send![super(self), insertText: string, replacementRange: replacement] };
            trace("ime.insertText.done", || view_state(self));
        }

        #[unsafe(method(unmarkText))]
        fn unmark_text(&self) {
            trace("ime.unmarkText", || view_state(self));
            // SAFETY: 同上。
            let _: () = unsafe { msg_send![super(self), unmarkText] };
        }

        #[unsafe(method(setString:))]
        fn set_string(&self, string: &NSString) {
            trace("text.setString", || format!("newLen={} before: {}", string.length(), view_state(self)));
            // SAFETY: 同上。
            let _: () = unsafe { msg_send![super(self), setString: string] };
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            trace("view.keyDown", || {
                format!("code={} chars={:?} {}", event.keyCode(), event.characters().map(|c| c.to_string()), view_state(self))
            });
            // SAFETY: 同上。
            let _: () = unsafe { msg_send![super(self), keyDown: event] };
        }

        #[unsafe(method(becomeFirstResponder))]
        fn become_first_responder(&self) -> bool {
            // SAFETY: 同上。
            let ok: bool = unsafe { msg_send![super(self), becomeFirstResponder] };
            trace("view.becomeFirstResponder", || format!("ok={ok}"));
            ok
        }

        #[unsafe(method(resignFirstResponder))]
        fn resign_first_responder(&self) -> bool {
            trace("view.resignFirstResponder", || view_state(self));
            // SAFETY: 同上。
            unsafe { msg_send![super(self), resignFirstResponder] }
        }
    }
);

define_class!(
    /// 追踪用输入上下文：记录按键交给输入法、丢弃标记文本、激活与停用。
    #[unsafe(super(NSTextInputContext))]
    #[thread_kind = MainThreadOnly]
    #[name = "AgentAssistantRSTracingInputContext"]
    struct TracingInputContext;

    impl TracingInputContext {
        #[unsafe(method(handleEvent:))]
        fn handle_event(&self, event: &NSEvent) -> bool {
            // SAFETY: 调用父类同名方法，参数原样传递。
            let handled: bool = unsafe { msg_send![super(self), handleEvent: event] };
            trace("ctx.handleEvent", || format!("type={:?} code={} handled={handled}", event.r#type(), event.keyCode()));
            handled
        }

        #[unsafe(method(discardMarkedText))]
        fn discard_marked_text(&self) {
            trace("ctx.discardMarkedText", String::new);
            // SAFETY: 同上。
            let _: () = unsafe { msg_send![super(self), discardMarkedText] };
        }

        #[unsafe(method(activate))]
        fn activate(&self) {
            trace("ctx.activate", String::new);
            // SAFETY: 同上。
            let _: () = unsafe { msg_send![super(self), activate] };
        }

        #[unsafe(method(deactivate))]
        fn deactivate(&self) {
            trace("ctx.deactivate", String::new);
            // SAFETY: 同上。
            let _: () = unsafe { msg_send![super(self), deactivate] };
        }
    }
);
