//! 快捷键注册检查接口的 macOS 实现（任务单 08）：用 global-hotkey 试注册再立即注销。

use agentassistant_core::ports::HotkeyProbe;
use agentassistant_core::settings::KeyboardShortcut;
use global_hotkey::GlobalHotKeyManager;

/// 以试注册判断快捷键是否可用。
pub struct GlobalHotkeyProbe;

impl HotkeyProbe for GlobalHotkeyProbe {
    /// 键码没有对应按键、或系统/其他应用已占用时返回 false。
    /// 调用时应用自己的全局快捷键已暂停（设置窗口打开期间），不会与自己冲突。
    fn can_register(&self, shortcut: &KeyboardShortcut) -> bool {
        let Some(hotkey) = crate::hotkeys::hotkey_for(shortcut) else {
            return false;
        };
        let Ok(manager) = GlobalHotKeyManager::new() else {
            return false;
        };
        let ok = manager.register(hotkey).is_ok();
        if ok {
            let _ = manager.unregister(hotkey);
        }
        ok
    }
}
