//! 全局快捷键（global-hotkey）：按 [`HotkeyPlan`] 注册，注册失败视为冲突（菜单追加
//! “（全局快捷键不可用）”由任务单 10 接）。事件在 `runloop` 事件泵里轮询。
//!
//! 角色与动作：Shelf → 展开/收起吊栏（01）；Latest → 打开最近文件（04）；Clipboard → 打开剪贴板历史（07）。
//! 加角色：在 [`HotkeyRole`] 加变体、在 [`action_for`] 绑定动作、在两个计划里给出按键。
//! 任务单 08 会把核心设置里的快捷键（Carbon 键码）换算成这里的 `HotKey`，并实现设置窗口期间的注销/重注册。

use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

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

/// 要注册的快捷键清单。
pub struct HotkeyPlan {
    pub bindings: Vec<(HotkeyRole, HotKey)>,
}

impl HotkeyPlan {
    /// 普通模式默认：⌃⌥Space。
    pub fn production() -> Self {
        let ctrl_opt = Some(Modifiers::CONTROL | Modifiers::ALT);
        Self {
            bindings: vec![
                (HotkeyRole::Shelf, HotKey::new(ctrl_opt, Code::Space)),
                (HotkeyRole::Latest, HotKey::new(ctrl_opt, Code::Enter)),
                (HotkeyRole::Clipboard, HotKey::new(ctrl_opt, Code::KeyV)),
            ],
        }
    }

    /// e2e：F17/F18/F19 + ⌃⌥⌘，避免与正在运行的正式版（或 Swift 版）冲突。
    pub fn e2e() -> Self {
        let test_mods = Some(Modifiers::CONTROL | Modifiers::ALT | Modifiers::META);
        Self {
            bindings: vec![
                (HotkeyRole::Shelf, HotKey::new(test_mods, Code::F17)),
                (HotkeyRole::Latest, HotKey::new(test_mods, Code::F18)),
                (HotkeyRole::Clipboard, HotKey::new(test_mods, Code::F19)),
            ],
        }
    }
}

struct Binding {
    role: HotkeyRole,
    hotkey: HotKey,
    registered: bool,
}

/// 已注册的全局快捷键；析构时注销。
pub struct Hotkeys {
    manager: GlobalHotKeyManager,
    bindings: Vec<Binding>,
}

impl Hotkeys {
    /// 按计划逐个注册。单个注册失败不算错误（记为不可用）；管理器无法创建才返回错误。
    pub fn new(plan: &HotkeyPlan) -> Result<Self, String> {
        let manager =
            GlobalHotKeyManager::new().map_err(|e| format!("无法初始化全局快捷键：{e}"))?;
        let bindings = plan
            .bindings
            .iter()
            .map(|&(role, hotkey)| Binding {
                role,
                hotkey,
                registered: manager.register(hotkey).is_ok(),
            })
            .collect();
        Ok(Self { manager, bindings })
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
        let mut suffix = format!("（{}）", describe(&binding.hotkey));
        if !binding.registered {
            suffix.push_str("（全局快捷键不可用）");
        }
        suffix
    }

    fn role_of(&self, id: u32) -> Option<HotkeyRole> {
        self.bindings
            .iter()
            .find(|b| b.registered && b.hotkey.id() == id)
            .map(|b| b.role)
    }
}

impl Drop for Hotkeys {
    fn drop(&mut self) {
        for binding in self.bindings.iter().filter(|b| b.registered) {
            let _ = self.manager.unregister(binding.hotkey);
        }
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
