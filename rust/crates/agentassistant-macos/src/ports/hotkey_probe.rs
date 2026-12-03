//! 快捷键注册检查接口的 macOS 实现（任务单 08）：用 global-hotkey 试注册再立即注销。

use agentassistant_core::ports::HotkeyProbe;
use agentassistant_core::settings::KeyboardShortcut;

/// 以试注册判断快捷键是否可用。
pub struct GlobalHotkeyProbe;

impl HotkeyProbe for GlobalHotkeyProbe {
    /// 键码没有对应按键、或系统/其他应用已占用时返回 false。
    /// 试注册用应用常驻的进程共用管理器（[`crate::hotkeys::shared_manager`]）：同一进程不能再建第二个管理器。
    /// 调用时应用自己的全局快捷键已暂停（设置窗口打开期间），不会与自己冲突；
    /// 其他进程以独占方式注册的组合会注册失败，判为占用。
    fn can_register(&self, shortcut: &KeyboardShortcut) -> bool {
        let Some(hotkey) = crate::hotkeys::hotkey_for(shortcut) else {
            return false;
        };
        let Ok(manager) = crate::hotkeys::shared_manager() else {
            return false;
        };
        let ok = manager.register(hotkey).is_ok();
        if ok {
            let _ = manager.unregister(hotkey);
        }
        ok
    }
}

#[cfg(feature = "e2e")]
/// e2e 的快捷键试注册：只有测试专用组合（[`is_e2e_probe_combo`]）走真实 [`GlobalHotkeyProbe`]，
/// 其余一律视为可注册（不去真实注册 ⌃⌥Space 等可能正被正式版占用的组合）。
pub struct E2eHotkeyProbe;

#[cfg(feature = "e2e")]
/// 是否为 e2e 真实试注册专用组合：⌃⌥⌘ + F13/F14/F15/F16（Carbon 键码 105/107/113/106）。
/// 与 e2e 常驻注册的 ⌃⌥⌘F17–F19 不重叠，也不与正式版、Swift 版的组合冲突。
pub fn is_e2e_probe_combo(shortcut: &KeyboardShortcut) -> bool {
    use agentassistant_core::settings::{MOD_COMMAND, MOD_CONTROL, MOD_OPTION};
    shortcut.modifiers == MOD_CONTROL | MOD_OPTION | MOD_COMMAND
        && matches!(shortcut.key_code, 105 | 106 | 107 | 113)
}

#[cfg(feature = "e2e")]
impl HotkeyProbe for E2eHotkeyProbe {
    fn can_register(&self, shortcut: &KeyboardShortcut) -> bool {
        !is_e2e_probe_combo(shortcut) || GlobalHotkeyProbe.can_register(shortcut)
    }
}
