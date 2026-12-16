//! `--e2e` 模式——外壳测试接缝。
//!
//! 流程：隔离数据根（`--data-dir` 指定，否则新建临时目录；绝不使用环境变量或默认数据根）→
//! 以 e2e 配置装配真实 AppKit 对象（测试快捷键、无模态对话框）→ 依次运行 [`SCENARIOS`] →
//! 打印 `AgentAssistantRS e2e: PASS` 或 `AgentAssistantRS e2e: FAIL: <场景>: <原因>`，退出码 0/1。
//! 看门狗：整体超过 [`WATCHDOG`] 直接以失败退出，保证 GUI 进程必定自行结束。
//!
//! 加场景：在本目录新建 `<功能>.rs`，写 `pub fn run(e: &mut E2e) -> E2eResult`，
//! 再在 [`SCENARIOS`] 末尾追加一行。场景共享同一个 App 与数据根，结束前应恢复吊栏收起等可见状态；
//! 需要干净存储目录时调用 [`E2e::clear_files`]。

mod add_files;
mod auto_select;
mod click_only;
mod clipboard;
mod hotkey_probe;
mod ime;
mod ime_focus;
mod latest_all;
mod menus;
mod modal;
mod open_edit;
mod prefs;
mod quit;
mod reading;
mod screenshot;
mod settings;
mod shelf_cards;
mod shelf_focus;
mod single_click;
mod skeleton;
mod sleep;
mod trace;
mod trigger;

use std::cell::Cell;
use std::panic::{self, AssertUnwindSafe};
use std::path::PathBuf;
use std::process::ExitCode;
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentassistant_core::testing::{ControlledClock, TempDir};
use agentassistant_core::DataRoot;
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSApplicationDidBecomeActiveNotification,
    NSEventMask, NSRunningApplication,
};
use objc2_foundation::{NSDate, NSDefaultRunLoopMode, NSNotification, NSNotificationCenter};

use crate::app::{self, App, AppConfig};
use crate::launch::LaunchOptions;

pub use hotkey_probe::hold_hotkey_main;

/// 场景返回值：`Err` 为失败原因。
pub type E2eResult = Result<(), String>;

/// 断言宏：条件不成立时以格式化文案返回 `Err`。
macro_rules! ensure {
    ($cond:expr, $($msg:tt)+) => {
        if !$cond {
            return Err(format!($($msg)+));
        }
    };
}
pub(crate) use ensure;

/// 一个场景：名称与入口函数。
type Scenario = (&'static str, fn(&mut E2e) -> E2eResult);

/// 场景注册表，按顺序执行；新场景追加在末尾。
const SCENARIOS: &[Scenario] = &[
    ("偏好域隔离", prefs::run),
    ("骨架与示踪弹", skeleton::run),
    ("永不睡眠", sleep::run),
    ("永不睡眠菜单原地更新", sleep::run_in_place),
    ("吊栏卡片", shelf_cards::run),
    ("打开编辑拖出移出", open_edit::run),
    ("添加文件", add_files::run),
    ("剪贴板历史", clipboard::run),
    ("触发角与自动收起", trigger::run),
    ("拖入离开保持拖拽状态", trigger::run_drag_exit),
    (
        "右键菜单打开期间不触发角展开",
        trigger::run_status_menu_open,
    ),
    // 截图接收故意排在会推进受控时钟的场景之后：每个场景开始前时钟都会对齐回真实时间，
    // 场景顺序不应影响结果（此前它必须排在吊栏卡片之前）。
    ("截图接收", screenshot::run),
    ("设置窗口", settings::run),
    ("设置保存经真实试注册", hotkey_probe::run),
    ("菜单、关于、退出保护", menus::run),
    ("模态期间事件泵", modal::run),
    ("单击吊栏卡片即打开", single_click::run),
    ("单击卡片打开吊栏全部可见文件", single_click::run_visible),
    ("⌃⌥Return 打开吊栏默认展示的全部文件", latest_all::run),
    ("系统自动选中的标签不记访问", auto_select::run),
    ("编辑窗口内只认鼠标点击标签记访问", click_only::run),
    ("中文输入法组字期间不跳字", ime::run),
    ("经吊栏卡片打开后真实输入法组字上屏", ime_focus::run),
    ("输入诊断追踪", trace::run),
    ("组字时展开吊栏不抢焦点", shelf_focus::run_composing),
    ("吊栏收起后把键盘焦点还给编辑窗口", shelf_focus::run_return),
    (
        "焦点在其他应用时吊栏收起不激活本应用",
        shelf_focus::run_background,
    ),
    ("阅读视图 Markdown CSV JSON", reading::run),
];

/// 整体超时。
const WATCHDOG: Duration = Duration::from_secs(150);

/// 场景上下文：访问 App、推进事件循环、控制时钟、观测激活、布置测试数据。
pub struct E2e {
    mtm: MainThreadMarker,
    root: DataRoot,
    /// 注入核心的受控时钟（包着真实时钟）。
    clock: Arc<ControlledClock>,
    /// 本进程收到 `NSApplicationDidBecomeActiveNotification` 的次数。
    activations: Rc<Cell<usize>>,
    /// 本次运行里报告的未验证 / 降级项（见 [`E2e::unverified`]）。
    unverified: std::cell::RefCell<Vec<String>>,
}

/// 未验证项的固定输出前缀：每个降级项独占一行 `AARS-E2E-UNVERIFIED: <项>｜<原因>`，
/// 由 `scripts/accept.sh` 解析汇总；存在任何未验证项时验收默认不通过。
pub const UNVERIFIED_PREFIX: &str = "AARS-E2E-UNVERIFIED: ";

/// 激活观测的起点（见 [`E2e::activation_mark`]）。
#[derive(Debug, Clone, Copy)]
pub struct ActivationMark(usize);

/// “应用已激活”通知的观察者；析构时注销。
struct ActivationObserver(Retained<ProtocolObject<dyn NSObjectProtocol>>);

impl ActivationObserver {
    fn install(count: Rc<Cell<usize>>) -> Self {
        let block = RcBlock::new(move |_: NonNull<NSNotification>| count.set(count.get() + 1));
        // SAFETY: 通知名是 AppKit 导出的常量；回调只在主线程（发送通知的线程）计数。
        let token = unsafe {
            NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                Some(NSApplicationDidBecomeActiveNotification),
                None,
                None,
                &block,
            )
        };
        Self(token)
    }
}

impl Drop for ActivationObserver {
    fn drop(&mut self) {
        // SAFETY: token 由 addObserverForName 返回，只注销一次。
        unsafe { NSNotificationCenter::defaultCenter().removeObserver(self.0.as_ref()) };
    }
}

impl E2e {
    /// 在 App 上执行一步操作。不要在闭包里推进事件循环（会与定时器重入冲突）。
    pub fn app<R>(&self, f: impl FnOnce(&mut App) -> R) -> R {
        app::with_app(f).expect("e2e：App 未安装或正被占用")
    }

    /// 推进主线程事件循环给定秒数：取出并分发 NSEvent，期间定时器照常触发。
    pub fn spin(&self, seconds: f64) {
        let nsapp = NSApplication::sharedApplication(self.mtm);
        let deadline = Instant::now() + Duration::from_secs_f64(seconds);
        while Instant::now() < deadline {
            let until = NSDate::dateWithTimeIntervalSinceNow(0.02);
            // SAFETY: NSDefaultRunLoopMode 是 Foundation 导出的常量字符串。
            let mode = unsafe { NSDefaultRunLoopMode };
            if let Some(event) = nsapp.nextEventMatchingMask_untilDate_inMode_dequeue(
                NSEventMask::Any,
                Some(&until),
                mode,
                true,
            ) {
                nsapp.sendEvent(&event);
            }
            nsapp.updateWindows();
        }
    }

    /// 反复推进事件循环直到条件成立或超时。输出：条件是否成立。
    pub fn wait_until(&self, timeout: f64, mut cond: impl FnMut(&mut App) -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs_f64(timeout);
        loop {
            if self.app(&mut cond) {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            self.spin(0.05);
        }
    }

    /// 记下激活观测起点，配合 [`E2e::activated_since`] 判断一段操作是否激活了本应用。
    pub fn activation_mark(&self) -> ActivationMark {
        ActivationMark(self.activations.get())
    }

    /// 自 `mark` 以来本应用是否被激活：成为系统前台应用（`NSRunningApplication`，与访达、Dock 同一视角），
    /// 或 AppKit 发过“已激活”通知。
    ///
    /// 不用 `NSApplication.isActive`：非激活面板成为 key 窗口（吊栏接收 ⌘V、Esc 所需）时它也报 true，
    /// 但系统前台应用不变、也不发激活通知，并不是激活。
    pub fn activated_since(&self, mark: ActivationMark) -> bool {
        NSRunningApplication::currentApplication().isActive() || self.activations.get() > mark.0
    }

    /// 登录会话的屏幕当前是否锁定（`ioreg` 里的 `CGSSessionScreenIsLocked`）。
    ///
    /// 锁屏时窗口服务器不让任何窗口成为 key 窗口，依赖“成为 key”的断言要降级（只验证面板声明了
    /// `canBecomeKeyWindow` 且已请求）；解锁后才做完整断言。读取失败按“未锁定”处理。
    /// 环境变量 `AARS_E2E_ASSUME_LOCKED=1` 时按“已锁定”处理：在解锁环境里检查各场景的锁屏降级路径
    /// 是否按条目降级（任务单 15）；依赖真实 key 状态的判断仍读真实窗口状态。
    pub fn screen_locked(&self) -> bool {
        if std::env::var_os("AARS_E2E_ASSUME_LOCKED").is_some_and(|v| v == "1") {
            return true;
        }
        let Ok(output) = std::process::Command::new("ioreg")
            .args(["-n", "Root", "-d1", "-a"])
            .output()
        else {
            return false;
        };
        let text = String::from_utf8_lossy(&output.stdout);
        text.split("CGSSessionScreenIsLocked")
            .nth(1)
            .is_some_and(|rest| {
                rest.chars()
                    .take(40)
                    .collect::<String>()
                    .contains("<true/>")
            })
    }

    /// 冻结受控时钟：之后核心读到的时间只随 [`E2e::advance_clock`] 前进，不受机器负载影响。
    pub fn freeze_clock(&self) {
        self.clock.freeze();
    }

    /// 把受控时钟向后推进给定秒数。
    pub fn advance_clock(&self, seconds: f64) {
        self.clock.advance(Duration::from_secs_f64(seconds));
    }

    /// 让受控时钟从当前读数继续跟随真实时间。
    pub fn resume_clock(&self) {
        self.clock.resume();
    }

    /// 报告一个未验证 / 降级项（环境不允许真实执行该断言）：以固定前缀行输出，不计为通过。
    /// 输入：被跳过或降级的检查项、原因。
    pub fn unverified(&self, item: &str, reason: &str) {
        println!("{UNVERIFIED_PREFIX}{item}｜{reason}");
        self.unverified
            .borrow_mut()
            .push(format!("{item}｜{reason}"));
    }

    /// 隔离数据根。
    pub fn root(&self) -> &DataRoot {
        &self.root
    }

    /// 在存储目录写入一个文件（直接落盘，模拟外部变化）。
    pub fn seed_file(&self, name: &str, contents: &str) -> E2eResult {
        let path = self.root.files_dir().join(name);
        std::fs::write(&path, contents).map_err(|e| format!("写入 {} 失败：{e}", path.display()))
    }

    /// 清空存储目录（含隐藏记录），供需要干净起点的场景使用。
    pub fn clear_files(&self) -> E2eResult {
        let dir = self.root.files_dir();
        let entries = std::fs::read_dir(&dir).map_err(|e| e.to_string())?;
        for entry in entries.flatten() {
            let path = entry.path();
            let result = if path.is_dir() {
                std::fs::remove_dir_all(&path)
            } else {
                std::fs::remove_file(&path)
            };
            result.map_err(|e| format!("清理 {} 失败：{e}", path.display()))?;
        }
        Ok(())
    }
}

/// 路径是否位于系统临时目录之下（按真实路径比较，防止用符号链接或 `..` 绕过）。
fn is_under_temp_dir(path: &std::path::Path) -> bool {
    let Ok(real) = path.canonicalize() else {
        return false;
    };
    [std::env::temp_dir(), PathBuf::from("/private/tmp")]
        .iter()
        .filter_map(|base| base.canonicalize().ok())
        .any(|base| real.starts_with(base))
}

/// `--e2e` 入口。输入：启动参数。输出：进程退出码（0 通过、1 失败）。
/// `--e2e-quit` 转入 [`quit::main`]：成功时进程由 AppKit 真实退出，不经这里返回。
pub fn main(opts: LaunchOptions) -> ExitCode {
    let watchdog = if opts.e2e_quit {
        quit::WATCHDOG
    } else {
        WATCHDOG
    };
    std::thread::spawn(move || {
        std::thread::sleep(watchdog);
        eprintln!(
            "AgentAssistantRS e2e: FAIL: 超时（{} 秒）",
            watchdog.as_secs()
        );
        std::process::exit(1);
    });

    // 偏好域隔离（复审3-1）：只能以 e2e 独立 bundle id 运行，并先清空 e2e 自己的偏好域。
    if let Err(reason) = prefs::reset_own_domain() {
        println!("AgentAssistantRS e2e: FAIL: 偏好域隔离: {reason}");
        return ExitCode::FAILURE;
    }

    // 隔离数据根：显式 --data-dir，否则新建临时目录（结束时删除）。
    // 场景会直接删除存储目录里的文件（`clear_files`），所以显式 --data-dir 必须在系统临时目录之下。
    if let Some(dir) = &opts.data_dir {
        if !is_under_temp_dir(dir) {
            println!(
                "AgentAssistantRS e2e: FAIL: --data-dir 必须位于系统临时目录之下（e2e 会删除其中的文件），实际 {}",
                dir.display()
            );
            return ExitCode::FAILURE;
        }
    }
    let temp = opts.data_dir.is_none().then(|| TempDir::new("e2e"));
    let root_path: PathBuf = match (&opts.data_dir, &temp) {
        (Some(dir), _) => dir.clone(),
        (None, Some(temp)) => temp.path().to_path_buf(),
        (None, None) => unreachable!(),
    };
    let root = DataRoot::new(root_path);

    if opts.e2e_quit {
        // 真实退出不会回到这里清理临时目录，所以要求外层脚本提供（并负责删除）数据根。
        if temp.is_some() {
            println!("AgentAssistantRS e2e-quit: FAIL: 需要 --data-dir（由外层脚本创建并清理）");
            return ExitCode::FAILURE;
        }
        return quit::main(root);
    }

    let outcome = run_scenarios(root);
    drop(temp);
    match outcome {
        Ok(()) => {
            println!("AgentAssistantRS e2e: PASS");
            ExitCode::SUCCESS
        }
        Err(reason) => {
            println!("AgentAssistantRS e2e: FAIL: {reason}");
            ExitCode::FAILURE
        }
    }
}

/// 以 e2e 配置装配真实 App 并安装为单例。输入：隔离数据根。
/// 输出：场景上下文与激活观察者（观察者须与上下文同生命周期）。调用方负责最终 `app::uninstall`。
fn assemble(root: DataRoot) -> Result<(E2e, ActivationObserver), String> {
    let mtm = MainThreadMarker::new().ok_or("e2e 必须在主线程运行")?;
    let nsapp = NSApplication::sharedApplication(mtm);
    nsapp.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    nsapp.finishLaunching();

    let clock = Arc::new(ControlledClock::new(crate::ports::local_clock()));
    let app = App::build(mtm, AppConfig::e2e(root.clone(), clock.clone()))
        .map_err(|e| format!("装配: {e}"))?;
    app::install(app);
    app::with_app(crate::trigger::park_pointer_for_e2e);

    let activations = Rc::new(Cell::new(0));
    let observer = ActivationObserver::install(activations.clone());
    let ctx = E2e {
        mtm,
        root,
        clock,
        activations,
        unverified: Default::default(),
    };
    ctx.spin(0.2);
    Ok((ctx, observer))
}

/// 装配 App 并依次运行场景；无论成败都卸载 App（移除菜单栏图标、注销快捷键）。
fn run_scenarios(root: DataRoot) -> Result<(), String> {
    let (mut ctx, _observer) = assemble(root)?;
    let mut result = Ok(());
    // 验收脚本自测用：模拟一个降级项，验证“未验证项默认不通过”的整条链路。
    if std::env::var_os("AARS_E2E_SIMULATE_UNVERIFIED").is_some() {
        ctx.unverified("模拟降级项", "AARS_E2E_SIMULATE_UNVERIFIED 触发");
    }
    // 开发时只跑部分场景：AARS_E2E_ONLY=<名称片段>，多个片段用 | 分隔（首个场景“偏好域隔离”总是执行）；
    // accept.sh 检测到即判失败。按功能挑场景见 scripts/e2e-feature.sh。
    let only = std::env::var("AARS_E2E_ONLY").ok();
    for (index, (name, scenario)) in SCENARIOS.iter().enumerate() {
        if only
            .as_deref()
            .is_some_and(|parts| index > 0 && !parts.split('|').any(|part| name.contains(part)))
        {
            continue;
        }
        // 每个场景从真实时间起步，消除场景间的受控时钟顺序依赖。
        ctx.clock.realign();
        let outcome = panic::catch_unwind(AssertUnwindSafe(|| scenario(&mut ctx)))
            .unwrap_or_else(|panic| Err(format!("panic: {}", panic_message(&panic))));
        match outcome {
            Ok(()) => println!("e2e: {name} ... ok"),
            Err(reason) => {
                result = Err(format!("{name}: {reason}"));
                break;
            }
        }
    }
    app::uninstall();
    let count = ctx.unverified.borrow().len();
    if result.is_ok() && count > 0 {
        println!("e2e: 共 {count} 个未验证项（已逐项以 {UNVERIFIED_PREFIX} 前缀输出）");
    }
    result
}

fn panic_message(payload: &Box<dyn std::any::Any + Send>) -> String {
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(|s| s.to_string()))
        .unwrap_or_else(|| "未知 panic".into())
}
