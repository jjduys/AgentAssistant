//! 快捷键注册检查接口：保存设置前试注册，失败即视为被系统或其他应用占用（任务单 08）。

use crate::settings::KeyboardShortcut;

/// 快捷键注册检查（只在主线程使用）。
pub trait HotkeyProbe {
    /// 试注册一个快捷键再立即注销。输入：快捷键。输出：能否注册成功（false 表示被占用或无法表示）。
    /// 调用时应用自己的全局快捷键已暂停（设置窗口打开期间），所以不会与自己冲突。
    fn can_register(&self, shortcut: &KeyboardShortcut) -> bool;
}
