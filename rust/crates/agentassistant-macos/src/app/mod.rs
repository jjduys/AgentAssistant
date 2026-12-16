//! 应用装配：`App` 持有核心门面与全部外壳组件，作为主线程单例存在线程局部变量里。
//!
//! - [`App::build`]：按 [`AppConfig`] 装配（普通模式与 `--e2e` 共用同一条装配路径，只差配置）；
//! - [`install`] / [`with_app`] / [`uninstall`]：单例管理。所有 AppKit 回调（定时器、托盘、菜单、
//!   快捷键）都经 `with_app` 拿到 `&mut App`；正被占用时（重入）返回 `None`，调用方应稍后重试；
//! - [`run`]：普通模式入口。
//!
//! 加功能：在 `App` 里给自己的组件预留字段已就位（见“功能组件”一段）；动作函数写在功能模块里，
//! 菜单项挂到 `menu.rs` 的分区表，周期性工作挂到 `runloop.rs` 的 `TICK_HOOKS`。

pub mod actions;
pub mod runloop;

use std::cell::RefCell;
use std::process::ExitCode;

#[cfg(feature = "e2e")]
use std::sync::Arc;

#[cfg(feature = "e2e")]
use agentassistant_core::testing::ControlledClock;
use agentassistant_core::{Assistant, DataRoot, Ports};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};

use crate::hotkeys::{HotkeyPlan, HotkeyRole, Hotkeys};
use crate::launch::LaunchOptions;
use crate::menu::ContextMenu;
use crate::shelf::Shelf;
use crate::tray::Tray;
use crate::{
    about, add_files, clipboard_monitor, dialogs, editor, main_menu, ports, screenshot_source,
    settings_window, sleep_menu, trigger,
};

/// 装配配置：普通模式与 e2e 的全部差异都集中在这里。
pub struct AppConfig {
    /// 数据根（e2e 下为隔离临时目录）。
    pub root: DataRoot,
    /// 固定的全局快捷键计划（e2e 的测试按键）；`None` 表示按设置里的三个快捷键注册（普通模式）。
    pub hotkeys: Option<HotkeyPlan>,
    /// 是否允许弹出模态对话框（e2e 下为 false，改为记录文案，见 `dialogs.rs`）。
    pub interactive: bool,
    /// 注入核心的系统接口（e2e 下把有系统副作用的换成内存实现）。
    pub ports: Ports,
    /// 是否轮询通用剪贴板（e2e 下为 false，绝不读写通用剪贴板）。
    pub poll_clipboard: bool,
    /// 是否使用系统截图事件（通知与工具栏检测）；e2e 为隔离目录模式，不使用。
    pub system_screenshot_events: bool,
}

impl AppConfig {
    /// 普通模式配置。
    pub fn production(root: DataRoot) -> Self {
        Self {
            root,
            hotkeys: None,
            interactive: true,
            ports: ports::system_ports(),
            poll_clipboard: true,
            system_screenshot_events: true,
        }
    }

    #[cfg(feature = "e2e")]
    /// e2e 配置：测试快捷键（F17/F18/F19 + ⌃⌥⌘）、无模态对话框、内存命令执行、
    /// 受控时钟（场景可冻结并推进时间，见 `e2e::E2e::advance_clock`）、截图隔离目录模式。
    pub fn e2e(root: DataRoot, clock: Arc<ControlledClock>) -> Self {
        let screenshot_dir = screenshot_source::e2e_watch_dir(&root);
        Self {
            root,
            hotkeys: Some(HotkeyPlan::e2e()),
            interactive: false,
            ports: ports::e2e_ports(clock, screenshot_dir),
            poll_clipboard: false,
            system_screenshot_events: false,
        }
    }
}

/// 应用单例：核心门面 + 外壳组件。只在主线程存在。
pub struct App {
    pub mtm: MainThreadMarker,
    /// 核心门面；外壳只通过它使用业务规则。
    pub assistant: Assistant,
    /// 吊栏面板。
    pub shelf: Shelf,
    /// 菜单栏图标（装配完成、菜单建好后才创建）。
    pub tray: Option<Tray>,
    /// 当前右键菜单及其动作表。
    pub menu: ContextMenu,
    /// 右键菜单被整体重建的次数（e2e 断言“睡眠状态刷新不重建菜单”用）。
    pub menu_rebuilds: u32,
    /// 全局快捷键。
    pub hotkeys: Hotkeys,
    /// 固定的快捷键计划（e2e）；`None` 时按设置注册。
    fixed_hotkeys: Option<HotkeyPlan>,
    /// 菜单栏定时器（0.1 秒事件泵）。
    pub ticker: Option<runloop::Ticker>,

    // —— 功能组件（占位已接线；各任务单只改自己的模块文件）——
    #[allow(dead_code)] // 任务单 03
    pub add_files: add_files::AddFiles,
    #[allow(dead_code)] // 任务单 04
    pub editors: editor::Editors,
    #[allow(dead_code)] // 任务单 05
    pub trigger: trigger::TriggerWatch,
    #[allow(dead_code)] // 任务单 06
    pub sleep_menu: sleep_menu::SleepMenu,
    pub clipboard: clipboard_monitor::ClipboardMonitor,
    pub settings_window: settings_window::SettingsWindow,
    #[allow(dead_code)] // 任务单 09
    pub screenshots: screenshot_source::ScreenshotSource,
    #[allow(dead_code)] // 关于窗口目前无外壳状态，字段留作接线位
    pub about: about::About,
    pub main_menu: main_menu::MainMenu,
}

impl App {
    /// 装配应用。输入：主线程标记与配置。输出：App；核心打开失败或系统组件创建失败时返回中文原因。
    pub fn build(mtm: MainThreadMarker, config: AppConfig) -> Result<Self, String> {
        dialogs::set_interactive(config.interactive);
        let system_screenshot_events = config.system_screenshot_events;
        let clock = config.ports.clock.clone();
        let assistant = Assistant::open(config.root, config.ports).map_err(|e| e.to_string())?;
        let plan = match &config.hotkeys {
            Some(fixed) => fixed.clone(),
            None => HotkeyPlan::from_settings(assistant.settings()),
        };
        let hotkeys = Hotkeys::new(&plan)?;
        let mut app = Self {
            mtm,
            assistant,
            shelf: Shelf::new(mtm, clock),
            tray: None,
            menu: ContextMenu::default(),
            menu_rebuilds: 0,
            hotkeys,
            fixed_hotkeys: config.hotkeys,
            ticker: None,
            add_files: add_files::AddFiles::new(mtm),
            editors: Default::default(),
            trigger: Default::default(),
            sleep_menu: Default::default(),
            clipboard: clipboard_monitor::ClipboardMonitor::new(config.poll_clipboard),
            settings_window: Default::default(),
            screenshots: screenshot_source::ScreenshotSource::new(system_screenshot_events),
            about: Default::default(),
            main_menu: Default::default(),
        };
        app.main_menu.install();
        app.tray = Some(Tray::new()?);
        app.refresh_menu();
        // 在启动返回前建立基线，避免首次定时器触发前的复制被忽略。
        clipboard_monitor::tick(&mut app);
        app.ticker = Some(runloop::Ticker::start(mtm));
        Ok(app)
    }

    /// 按当前设置（e2e 为固定测试按键）重新注册全局快捷键，并重建菜单让快捷键后缀跟上。
    pub fn reload_hotkeys(&mut self) {
        let plan = match &self.fixed_hotkeys {
            Some(fixed) => fixed.clone(),
            None => HotkeyPlan::from_settings(self.assistant.settings()),
        };
        self.hotkeys.reload(&plan);
        self.refresh_menu();
    }

    /// 按当前状态重建右键菜单并挂到菜单栏图标上（每次右键弹出前调用）。
    pub fn refresh_menu(&mut self) {
        crate::input_trace::trace("menu.rebuild", String::new);
        self.menu = crate::menu::build(self);
        self.menu_rebuilds += 1;
        self.trigger.track_status_menu(&self.menu);
        // 永不睡眠状态行（顶层第 0 项）的提示文字：muda 无 tooltip 接口，直接设给 NSMenuItem。
        self.menu
            .set_tooltip_at(0, &self.assistant.sleep_status_tooltip());
        if let Some(tray) = &self.tray {
            tray.set_menu(&self.menu);
            tray.set_tooltip(&self.tray_tooltip());
        }
    }

    /// 菜单栏图标提示（原版 `App.swift:227-230`）：触发角与三个快捷键；任一快捷键不可用时追加提示。
    pub fn tray_tooltip(&self) -> String {
        let s = self.assistant.settings();
        let failed = [HotkeyRole::Shelf, HotkeyRole::Latest, HotkeyRole::Clipboard]
            .iter()
            .any(|role| !self.hotkeys.is_registered(*role));
        format!(
            "AgentAssistant · {}展开 · {} 展开 / 收起 · {} 打开最近文件 · {} 剪贴板历史 · 右键设置{}",
            s.trigger_corner.title(),
            s.shelf_shortcut.display(),
            s.latest_shortcut.display(),
            s.clipboard_shortcut.display(),
            if failed { "（快捷键不可用，详情见关于）" } else { "" }
        )
    }
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// 安装应用单例，并接上托盘的同步事件回调。
pub fn install(app: App) {
    APP.with(|cell| *cell.borrow_mut() = Some(app));
    crate::tray::install_event_handler();
}

/// 卸载并销毁应用单例（停止定时器、移除菜单栏图标、注销快捷键）。
pub fn uninstall() {
    let app = APP.with(|cell| cell.borrow_mut().take());
    if let Some(mut app) = app {
        if let Some(ticker) = app.ticker.take() {
            ticker.stop();
        }
        drop(app);
    }
}

/// 在应用单例上执行操作。输出：`None` 表示尚未安装或正被占用（重入）。
pub fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|cell| {
        let mut guard = cell.try_borrow_mut().ok()?;
        guard.as_mut().map(f)
    })
}

/// App 当前是否正被占用（重入）。区别于“尚未安装/已卸载”：占用只是暂时的，调用方应稍后重试。
pub fn app_busy() -> bool {
    APP.with(|cell| cell.try_borrow_mut().is_err())
}

thread_local! {
    static DEFERRED: RefCell<Vec<Box<dyn FnOnce()>>> = const { RefCell::new(Vec::new()) };
}

/// 登记一件“借用释放后再做”的事：事件泵定时器在 `with_app` 返回（App 不再被占用）后执行，
/// 用于在 App 被占用时无法立即完成、又不能直接放行的保护性操作（退出、关闭窗口）。
pub fn defer(job: impl FnOnce() + 'static) {
    DEFERRED.with(|queue| queue.borrow_mut().push(Box::new(job)));
}

/// 执行已登记的延后任务（任务可再次 `defer` 自己，留到下个周期）。事件泵在 App 借用之外调用。
pub fn run_deferred() {
    let jobs = DEFERRED.with(|queue| std::mem::take(&mut *queue.borrow_mut()));
    for job in jobs {
        job();
    }
}

/// 装配完成后按启动参数收尾：`--show` 启动即展开吊栏。输入：启动参数。
pub fn apply_launch_options(opts: &LaunchOptions) {
    if opts.show {
        with_app(actions::show_shelf);
    }
}

/// 普通模式入口：附属应用（无 Dock 图标），装配后进入 AppKit 主循环。
pub fn run(opts: LaunchOptions) -> ExitCode {
    let Some(mtm) = MainThreadMarker::new() else {
        eprintln!("AgentAssistantRS 必须在主线程启动");
        return ExitCode::FAILURE;
    };
    let nsapp = NSApplication::sharedApplication(mtm);
    nsapp.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    // 输入诊断追踪：只在给了 `--trace-input <日志文件>` 时开启；打不开文件只提示，不影响启动。
    if let Some(path) = &opts.trace_input {
        if let Err(message) = crate::input_trace::enable(path) {
            eprintln!("AgentAssistantRS: {message}");
        }
    }

    let built = opts
        .resolve_data_root()
        .map_err(|e| e.to_string())
        .and_then(|root| App::build(mtm, AppConfig::production(root)));
    let app = match built {
        Ok(app) => app,
        Err(message) => {
            dialogs::show_error_blocking(mtm, &message);
            return ExitCode::FAILURE;
        }
    };
    install(app);
    apply_launch_options(&opts);
    nsapp.run();
    ExitCode::SUCCESS
}
