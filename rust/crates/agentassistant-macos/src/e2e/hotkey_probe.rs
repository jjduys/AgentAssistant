//! e2e 场景·设置保存经真实试注册（真机缺陷“设置窗口无法保存快捷键”的回归测试）。
//!
//! 与“设置窗口”场景不同，这里保存的是测试专用组合 ⌃⌥⌘F13–F16（见 `ports::is_e2e_probe_combo`），
//! 它们经真实 `GlobalHotkeyProbe` 试注册，而应用的常驻快捷键管理器此时已存在（设置窗口打开期间暂停）：
//! 1. 未被占用的测试组合：保存成功、窗口关闭、设置生效，关闭后常驻快捷键恢复；
//! 2. 被另一进程（[`hold_hotkey_main`] 子进程，自己的管理器）占住的组合：保存被拒、提示占用、不写入；
//!    占用者退出后同一组合可保存——证明拒绝来自占用者而不是试注册本身失效。
//!
//! 绝不真实注册 ⌃⌥Space、⌃⌥Return、⌃⌥V、⌥A 等真实组合；占用者子进程自带 20 秒时限。

use std::io::{BufRead, BufReader, Read};
use std::process::{Child, ChildStdout, Command, ExitCode, Stdio};
use std::time::Duration;

use agentassistant_core::assistant::SHORTCUT_TAKEN_MESSAGE;
use agentassistant_core::ports::HotkeyProbe;
use agentassistant_core::settings::{
    AppSettings, KeyboardShortcut, MOD_COMMAND, MOD_CONTROL, MOD_OPTION,
};
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::GlobalHotKeyManager;

use super::settings::{click, open_window, window_visible};
use super::{ensure, E2e, E2eResult};
use crate::hotkeys::HotkeyRole;
use crate::ports::GlobalHotkeyProbe;

/// 占用者子进程的自我时限。
const HOLDER_LIMIT: Duration = Duration::from_secs(20);

/// 测试专用组合 ⌃⌥⌘ + 给定 Carbon 键码。
fn test_combo(key_code: u32, label: &str) -> KeyboardShortcut {
    KeyboardShortcut {
        key_code,
        modifiers: MOD_CONTROL | MOD_OPTION | MOD_COMMAND,
        key_label: label.into(),
    }
}

/// `--e2e-hold-hotkey` 入口：用本进程自己的管理器注册 ⌃⌥⌘F16，打印 `HOLDING` 后一直持有，
/// 直到标准输入关闭（父进程结束测试）或超过 [`HOLDER_LIMIT`]。注册失败打印 `HOLD-FAIL: <原因>` 并以 1 退出。
pub fn hold_hotkey_main() -> ExitCode {
    std::thread::spawn(|| {
        std::thread::sleep(HOLDER_LIMIT);
        std::process::exit(2);
    });
    let hotkey = HotKey::new(
        Some(Modifiers::CONTROL | Modifiers::ALT | Modifiers::META),
        Code::F16,
    );
    let held = GlobalHotKeyManager::new()
        .map_err(|e| e.to_string())
        .and_then(|m| m.register(hotkey).map(|()| m).map_err(|e| e.to_string()));
    let manager = match held {
        Ok(manager) => manager,
        Err(reason) => {
            println!("HOLD-FAIL: {reason}");
            return ExitCode::FAILURE;
        }
    };
    println!("HOLDING");
    let _ = std::io::stdin().read_to_end(&mut Vec::new());
    let _ = manager.unregister(hotkey);
    ExitCode::SUCCESS
}

/// 正在占用 ⌃⌥⌘F16 的子进程；析构时关闭其标准输入并等待退出。
struct Holder {
    child: Child,
    _stdout: BufReader<ChildStdout>,
}

impl Holder {
    /// 启动占用者并等它报告 `HOLDING`。
    fn start() -> Result<Self, String> {
        let exe = std::env::current_exe().map_err(|e| format!("找不到本程序路径：{e}"))?;
        let mut child = Command::new(exe)
            .arg("--e2e-hold-hotkey")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("无法启动占用者子进程：{e}"))?;
        let mut stdout = BufReader::new(child.stdout.take().expect("已设 piped"));
        let mut line = String::new();
        let _ = stdout.read_line(&mut line);
        let holder = Self {
            child,
            _stdout: stdout,
        };
        ensure!(
            line.trim() == "HOLDING",
            "占用者应已占住 ⌃⌥⌘F16，实际输出：{line:?}"
        );
        Ok(holder)
    }

    /// 关闭标准输入让占用者注销并退出，等待其结束。
    fn release(mut self) -> E2eResult {
        drop(self.child.stdin.take());
        let status = self.child.wait().map_err(|e| e.to_string())?;
        ensure!(status.success(), "占用者应正常退出：{status}");
        Ok(())
    }
}

impl Drop for Holder {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

/// 打开设置窗口，把三个快捷键录成给定值并点保存。输出：保存后窗口里的提示文案（成功时为空、窗口已关）。
fn save_shortcuts(e: &E2e, shortcuts: [&KeyboardShortcut; 3]) -> Result<String, String> {
    let c = open_window(e)?;
    ensure!(
        !e.app(|app| app.hotkeys.is_registered(HotkeyRole::Shelf)),
        "设置窗口打开期间常驻快捷键应暂停"
    );
    for (recorder, shortcut) in c.recorders.iter().zip(shortcuts) {
        recorder.set_shortcut(shortcut.clone());
    }
    click(&c.save);
    Ok(c.message.stringValue().to_string())
}

pub fn run(e: &mut E2e) -> E2eResult {
    let f13 = test_combo(105, "F13");
    let f14 = test_combo(107, "F14");
    let f15 = test_combo(113, "F15");
    let f16 = test_combo(106, "F16");
    ensure!(
        e.app(|app| app.hotkeys.is_registered(HotkeyRole::Shelf)),
        "场景开始时常驻快捷键管理器应已注册测试快捷键"
    );

    // —— 1. 常驻管理器已存在时，未被占用的测试组合应能保存 ——
    let message = save_shortcuts(e, [&f13, &f14, &f15])?;
    ensure!(
        !window_visible(e),
        "未被占用的组合应保存成功并关闭窗口，提示：{message}"
    );
    let saved = e.app(|app| app.assistant.settings().clone());
    ensure!(
        saved.latest_shortcut == f14,
        "最近文件快捷键应为 ⌃⌥⌘F14，实际 {}",
        saved.latest_shortcut.display()
    );
    ensure!(
        e.app(|app| app.hotkeys.is_registered(HotkeyRole::Shelf)),
        "保存关闭后常驻快捷键应恢复"
    );

    // —— 2. 被另一进程占住的组合应判为占用 ——
    let holder = Holder::start()?;
    ensure!(
        !GlobalHotkeyProbe.can_register(&f16),
        "被占用者进程占住的 ⌃⌥⌘F16 应判为不可注册"
    );
    let message = save_shortcuts(e, [&f13, &f16, &f15])?;
    ensure!(
        window_visible(e) && message == SHORTCUT_TAKEN_MESSAGE,
        "被占用的组合应拒绝保存并提示占用，提示：{message}"
    );
    ensure!(
        e.app(|app| app.assistant.settings().latest_shortcut == f14),
        "被拒绝的设置不应生效"
    );
    // 关闭窗口（取消），占用者退出后同一组合应可保存。
    let c = open_window(e)?;
    click(&c.cancel);
    ensure!(!window_visible(e), "取消应关闭窗口");
    holder.release()?;
    let message = save_shortcuts(e, [&f13, &f16, &f15])?;
    ensure!(
        !window_visible(e),
        "占用者退出后 ⌃⌥⌘F16 应可保存，提示：{message}"
    );

    // —— 收尾：恢复默认设置（默认组合不走真实试注册）——
    let c = open_window(e)?;
    click(&c.reset);
    click(&c.save);
    ensure!(!window_visible(e), "恢复默认后应保存成功");
    ensure!(
        e.app(|app| app.assistant.settings().clone()) == AppSettings::default(),
        "场景结束时应回到默认设置"
    );
    ensure!(
        e.app(|app| app.hotkeys.is_registered(HotkeyRole::Shelf)),
        "场景结束时常驻快捷键应已恢复"
    );
    Ok(())
}
