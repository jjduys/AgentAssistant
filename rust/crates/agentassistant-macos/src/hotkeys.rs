//! 全局快捷键（global-hotkey）：按 [`HotkeyPlan`] 注册，注册失败视为冲突（菜单追加
//! “（全局快捷键不可用）”由任务单 10 接）。事件在 `runloop` 事件泵里轮询。
//!
//! 角色与动作：Shelf → 展开/收起吊栏（01）；Latest → 打开最近文件（04）；Clipboard → 打开剪贴板历史（07）。
//! 加角色：在 [`HotkeyRole`] 加变体、在 [`action_for`] 绑定动作、在两个计划里给出按键。
//! 普通模式的按键来自核心设置（Carbon 键码换算成 `HotKey`，见 [`hotkey_for`]）；设置窗口打开期间 `suspend`，
//! 关闭后 `reload`（见 `settings_window.rs`）。

use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use std::sync::OnceLock;

use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

use agentassistant_core::settings::{
    AppSettings, KeyboardShortcut, MOD_COMMAND, MOD_CONTROL, MOD_OPTION, MOD_SHIFT,
};

use crate::app::{actions, App};

/// 快捷键对应的功能。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyRole {
    /// 展开 / 收起吊栏。
    Shelf,
    /// 打开最近文件（⌃⌥Return；没有文件时展开吊栏）。
    Latest,
    /// 打开剪贴板历史（⌃⌥V）。
    Clipboard,
}

/// 角色 → 动作。
fn action_for(role: HotkeyRole) -> fn(&mut App) {
    match role {
        HotkeyRole::Shelf => actions::toggle_shelf,
        HotkeyRole::Latest => crate::editor::open_latest,
        HotkeyRole::Clipboard => crate::clipboard_monitor::open_history,
    }
}

/// 计划里的一个按键绑定。
#[derive(Clone)]
pub struct PlanBinding {
    pub role: HotkeyRole,
    /// 要注册的按键；`None` 表示无法表示（设置里的键码没有对应的按键），按“不可用”处理。
    pub hotkey: Option<HotKey>,
    /// 菜单里显示的快捷键；`None` 时由按键本身推出。
    pub label: Option<String>,
}

/// 要注册的快捷键清单。
#[derive(Clone)]
pub struct HotkeyPlan {
    pub bindings: Vec<PlanBinding>,
}

impl HotkeyPlan {
    /// 按设置里的三个快捷键构建（普通模式）。输入：当前设置。
    pub fn from_settings(settings: &AppSettings) -> Self {
        let bind = |role, shortcut: &KeyboardShortcut| PlanBinding {
            role,
            hotkey: hotkey_for(shortcut),
            label: Some(shortcut.display()),
        };
        Self {
            bindings: vec![
                bind(HotkeyRole::Shelf, &settings.shelf_shortcut),
                bind(HotkeyRole::Latest, &settings.latest_shortcut),
                bind(HotkeyRole::Clipboard, &settings.clipboard_shortcut),
            ],
        }
    }

    #[cfg(feature = "e2e")]
    /// e2e：F17/F18/F19 + ⌃⌥⌘，避免与正在运行的正式版（或 Swift 版）冲突。
    /// 与设置无关：e2e 里保存设置不会改变实际注册的按键。
    pub fn e2e() -> Self {
        let test_mods = Some(Modifiers::CONTROL | Modifiers::ALT | Modifiers::META);
        let bind = |role, code| PlanBinding {
            role,
            hotkey: Some(HotKey::new(test_mods, code)),
            label: None,
        };
        Self {
            bindings: vec![
                bind(HotkeyRole::Shelf, Code::F17),
                bind(HotkeyRole::Latest, Code::F18),
                bind(HotkeyRole::Clipboard, Code::F19),
            ],
        }
    }
}

/// 本进程唯一的全局快捷键管理器：首次调用时创建（应在主线程），进程结束前不释放。
///
/// 输出：管理器；无法创建时返回中文原因（之后每次调用返回同一原因）。
/// 为什么共用：global-hotkey 在 macOS 上每个管理器都向“应用事件目标”安装同一个 Carbon 处理函数，
/// 同一进程里已有管理器时再 `GlobalHotKeyManager::new()` 会失败（实测 `No such process (os error 3)`）。
/// 所以常驻注册（[`Hotkeys`]）与设置保存时的试注册（`ports::GlobalHotkeyProbe`）都必须用它。
pub fn shared_manager() -> Result<&'static GlobalHotKeyManager, String> {
    static MANAGER: OnceLock<Result<GlobalHotKeyManager, String>> = OnceLock::new();
    MANAGER
        .get_or_init(|| {
            GlobalHotKeyManager::new().map_err(|e| format!("无法初始化全局快捷键：{e}"))
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// 设置里的快捷键 → global-hotkey 的按键；键码没有对应按键时为 `None`。
pub fn hotkey_for(shortcut: &KeyboardShortcut) -> Option<HotKey> {
    let code = code_for_key_code(shortcut.key_code)?;
    let mut mods = Modifiers::empty();
    for (bit, flag) in [
        (MOD_CONTROL, Modifiers::CONTROL),
        (MOD_OPTION, Modifiers::ALT),
        (MOD_SHIFT, Modifiers::SHIFT),
        (MOD_COMMAND, Modifiers::META),
    ] {
        if shortcut.modifiers & bit != 0 {
            mods |= flag;
        }
    }
    Some(HotKey::new(Some(mods), code))
}

/// macOS 虚拟键码（Carbon `kVK_*`）→ 按键。
fn code_for_key_code(key_code: u32) -> Option<Code> {
    Some(match key_code {
        0 => Code::KeyA,
        1 => Code::KeyS,
        2 => Code::KeyD,
        3 => Code::KeyF,
        4 => Code::KeyH,
        5 => Code::KeyG,
        6 => Code::KeyZ,
        7 => Code::KeyX,
        8 => Code::KeyC,
        9 => Code::KeyV,
        11 => Code::KeyB,
        12 => Code::KeyQ,
        13 => Code::KeyW,
        14 => Code::KeyE,
        15 => Code::KeyR,
        16 => Code::KeyY,
        17 => Code::KeyT,
        18 => Code::Digit1,
        19 => Code::Digit2,
        20 => Code::Digit3,
        21 => Code::Digit4,
        22 => Code::Digit6,
        23 => Code::Digit5,
        24 => Code::Equal,
        25 => Code::Digit9,
        26 => Code::Digit7,
        27 => Code::Minus,
        28 => Code::Digit8,
        29 => Code::Digit0,
        30 => Code::BracketRight,
        31 => Code::KeyO,
        32 => Code::KeyU,
        33 => Code::BracketLeft,
        34 => Code::KeyI,
        35 => Code::KeyP,
        36 => Code::Enter,
        37 => Code::KeyL,
        38 => Code::KeyJ,
        39 => Code::Quote,
        40 => Code::KeyK,
        41 => Code::Semicolon,
        42 => Code::Backslash,
        43 => Code::Comma,
        44 => Code::Slash,
        45 => Code::KeyN,
        46 => Code::KeyM,
        47 => Code::Period,
        48 => Code::Tab,
        49 => Code::Space,
        50 => Code::Backquote,
        51 => Code::Backspace,
        53 => Code::Escape,
        64 => Code::F17,
        65 => Code::NumpadDecimal,
        67 => Code::NumpadMultiply,
        69 => Code::NumpadAdd,
        75 => Code::NumpadDivide,
        76 => Code::NumpadEnter,
        78 => Code::NumpadSubtract,
        79 => Code::F18,
        80 => Code::F19,
        81 => Code::NumpadEqual,
        82 => Code::Numpad0,
        83 => Code::Numpad1,
        84 => Code::Numpad2,
        85 => Code::Numpad3,
        86 => Code::Numpad4,
        87 => Code::Numpad5,
        88 => Code::Numpad6,
        89 => Code::Numpad7,
        90 => Code::F20,
        91 => Code::Numpad8,
        92 => Code::Numpad9,
        96 => Code::F5,
        97 => Code::F6,
        98 => Code::F7,
        99 => Code::F3,
        100 => Code::F8,
        101 => Code::F9,
        103 => Code::F11,
        105 => Code::F13,
        106 => Code::F16,
        107 => Code::F14,
        109 => Code::F10,
        111 => Code::F12,
        113 => Code::F15,
        115 => Code::Home,
        116 => Code::PageUp,
        117 => Code::Delete,
        118 => Code::F4,
        119 => Code::End,
        120 => Code::F2,
        121 => Code::PageDown,
        122 => Code::F1,
        123 => Code::ArrowLeft,
        124 => Code::ArrowRight,
        125 => Code::ArrowDown,
        126 => Code::ArrowUp,
        _ => return None,
    })
}

struct Binding {
    role: HotkeyRole,
    hotkey: Option<HotKey>,
    label: Option<String>,
    registered: bool,
}

/// 已注册的全局快捷键；析构时注销（管理器本身是进程共用的，见 [`shared_manager`]）。
pub struct Hotkeys {
    manager: &'static GlobalHotKeyManager,
    bindings: Vec<Binding>,
}

impl Hotkeys {
    /// 按计划逐个注册。单个注册失败不算错误（记为不可用）；管理器无法创建才返回错误。
    pub fn new(plan: &HotkeyPlan) -> Result<Self, String> {
        let manager = shared_manager()?;
        let mut hotkeys = Self {
            manager,
            bindings: Vec::new(),
        };
        hotkeys.reload(plan);
        Ok(hotkeys)
    }

    /// 注销现有全部快捷键，再按新计划重新注册（设置窗口关闭、设置保存后调用）。
    pub fn reload(&mut self, plan: &HotkeyPlan) {
        self.suspend();
        self.bindings = plan
            .bindings
            .iter()
            .map(|b| Binding {
                role: b.role,
                hotkey: b.hotkey,
                label: b.label.clone(),
                registered: b.hotkey.is_some_and(|k| self.manager.register(k).is_ok()),
            })
            .collect();
    }

    /// 暂停：注销全部快捷键（设置窗口打开期间，让录入器能收到当前的全局快捷键）。
    /// 之后各角色都视为不可用，直到 [`Hotkeys::reload`]。
    pub fn suspend(&mut self) {
        for binding in &mut self.bindings {
            if let (true, Some(hotkey)) = (binding.registered, binding.hotkey) {
                let _ = self.manager.unregister(hotkey);
            }
            binding.registered = false;
        }
    }

    /// 某角色的快捷键是否注册成功。
    pub fn is_registered(&self, role: HotkeyRole) -> bool {
        self.bindings.iter().any(|b| b.role == role && b.registered)
    }

    /// 菜单项标题后缀：`（<快捷键>）`；注册失败再追加“（全局快捷键不可用）”。
    pub fn menu_suffix(&self, role: HotkeyRole) -> String {
        let Some(binding) = self.bindings.iter().find(|b| b.role == role) else {
            return String::new();
        };
        let shown = binding
            .label
            .clone()
            .or_else(|| binding.hotkey.as_ref().map(describe))
            .unwrap_or_default();
        let mut suffix = format!("（{shown}）");
        if !binding.registered {
            suffix.push_str("（全局快捷键不可用）");
        }
        suffix
    }

    fn role_of(&self, id: u32) -> Option<HotkeyRole> {
        self.bindings
            .iter()
            .find(|b| b.registered && b.hotkey.is_some_and(|k| k.id() == id))
            .map(|b| b.role)
    }
}

impl Drop for Hotkeys {
    fn drop(&mut self) {
        self.suspend();
    }
}

/// 快捷键的显示串，如 `⌃⌥V`（修饰键顺序同 macOS：⌃⌥⇧⌘）。
fn describe(hotkey: &HotKey) -> String {
    let mut out = String::new();
    for (flag, symbol) in [
        (Modifiers::CONTROL, '⌃'),
        (Modifiers::ALT, '⌥'),
        (Modifiers::SHIFT, '⇧'),
        (Modifiers::META, '⌘'),
    ] {
        if hotkey.mods.contains(flag) {
            out.push(symbol);
        }
    }
    let key = match hotkey.key {
        Code::Space => "Space".to_string(),
        Code::Enter => "Return".to_string(),
        other => {
            let name = other.to_string();
            name.strip_prefix("Key")
                .or_else(|| name.strip_prefix("Digit"))
                .unwrap_or(&name)
                .to_string()
        }
    };
    out + &key
}

/// 处理快捷键按下事件（事件泵调用）。
pub fn pump_events(app: &mut App) {
    while let Ok(event) = GlobalHotKeyEvent::receiver().try_recv() {
        if event.state() != HotKeyState::Pressed {
            continue;
        }
        if let Some(role) = app.hotkeys.role_of(event.id()) {
            action_for(role)(app);
        }
    }
}

#[cfg(feature = "e2e")]
/// e2e 专用触发入口：执行某角色快捷键按下时的同一个处理函数（[`pump_events`] 收到按下事件后调用的
/// [`action_for`]），不注册、不合成真实按键（e2e 不注册 ⌃⌥Return 等真实组合）。
pub fn trigger_for_e2e(app: &mut App, role: HotkeyRole) {
    action_for(role)(app);
}
