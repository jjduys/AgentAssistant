//! 假快捷键注册检查：默认全部可注册，可指定若干快捷键为“被占用”。

use std::cell::RefCell;

use crate::ports::HotkeyProbe;
use crate::settings::KeyboardShortcut;

/// 假快捷键注册检查。
#[derive(Debug, Default)]
pub struct FakeHotkeyProbe {
    taken: RefCell<Vec<KeyboardShortcut>>,
}

impl FakeHotkeyProbe {
    /// 把某个快捷键标为被系统或其他应用占用（按键码与修饰位比较）。
    pub fn occupy(&self, shortcut: KeyboardShortcut) {
        self.taken.borrow_mut().push(shortcut);
    }

    /// 释放全部占用。
    pub fn release_all(&self) {
        self.taken.borrow_mut().clear();
    }
}

impl HotkeyProbe for FakeHotkeyProbe {
    fn can_register(&self, shortcut: &KeyboardShortcut) -> bool {
        !self.taken.borrow().iter().any(|t| t.same_keys(shortcut))
    }
}
