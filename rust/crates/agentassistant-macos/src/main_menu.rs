//! 应用主菜单（任务单 10，原版 `App.swift:96-107`）：应用（关于、设置… ⌘,、退出 ⌘Q）、
//! 编辑（撤销/剪切/复制/粘贴/全选）、文件（导入文件… ⌘O、关闭窗口 ⌘W）。
//!
//! 附属应用没有常驻菜单栏，但编辑窗口、设置窗口前台时这些快捷键需要生效（⌘C/⌘V、⌘W、⌘,、⌘O、⌘Q）。
//! 编辑类与退出走系统标准动作（沿响应链），自定义项（关于、设置、导入）经 muda 事件在事件泵里分发。
//! 退出（⌘Q）最终进入应用委托的 `applicationShouldTerminate`，退出保护在那里生效。

use std::collections::HashMap;

use tray_icon::menu::accelerator::{Accelerator, Code, Modifiers};
use tray_icon::menu::{Menu, MenuId, MenuItem, MenuItemKind, PredefinedMenuItem, Submenu};

use crate::menu::MenuAction;

/// 主菜单的外壳状态：菜单本体与自定义项的动作表。
#[derive(Default)]
pub struct MainMenu {
    menu: Option<Menu>,
    actions: HashMap<MenuId, MenuAction>,
}

impl MainMenu {
    /// 构建并安装为应用主菜单（`NSApp.mainMenu`）。只在主线程、装配时调用一次。
    pub fn install(&mut self) {
        let menu = Menu::new();
        let mut custom = |title: &str, accel: Option<(Modifiers, Code)>, action: MenuAction| {
            let item = MenuItem::new(
                title,
                true,
                accel.map(|(mods, key)| Accelerator::new(mods, key)),
            );
            self.actions.insert(item.id().clone(), action);
            item
        };

        let app_menu = Submenu::new("AgentAssistant", true);
        let about = custom("关于 AgentAssistant", None, crate::about::show);
        let settings = custom(
            "设置…",
            Some((Modifiers::META, Code::Comma)),
            crate::settings_window::open,
        );
        let import = custom(
            "导入文件…",
            Some((Modifiers::META, Code::KeyO)),
            crate::add_files::choose_files,
        );
        app_menu.append(&about).expect("追加主菜单项失败");
        app_menu.append(&settings).expect("追加主菜单项失败");
        app_menu
            .append(&PredefinedMenuItem::separator())
            .expect("追加主菜单项失败");
        app_menu
            .append(&PredefinedMenuItem::quit(Some("退出 AgentAssistant")))
            .expect("追加主菜单项失败");

        let edit_menu = Submenu::new("编辑", true);
        for item in [
            PredefinedMenuItem::undo(Some("撤销")),
            PredefinedMenuItem::cut(Some("剪切")),
            PredefinedMenuItem::copy(Some("复制")),
            PredefinedMenuItem::paste(Some("粘贴")),
            PredefinedMenuItem::select_all(Some("全选")),
        ] {
            edit_menu.append(&item).expect("追加主菜单项失败");
        }

        let file_menu = Submenu::new("文件", true);
        file_menu.append(&import).expect("追加主菜单项失败");
        file_menu
            .append(&PredefinedMenuItem::close_window(Some("关闭窗口")))
            .expect("追加主菜单项失败");

        menu.append(&app_menu).expect("追加主菜单失败");
        menu.append(&edit_menu).expect("追加主菜单失败");
        menu.append(&file_menu).expect("追加主菜单失败");
        menu.init_for_nsapp();
        self.menu = Some(menu);
    }

    /// 自定义项的动作（事件泵分发菜单点击时调用）。
    pub fn action_for(&self, id: &MenuId) -> Option<MenuAction> {
        self.actions.get(id).copied()
    }

    /// 结构：每个顶层菜单的 (标题, 子项标题列表，分隔线记为 `"-"`)（e2e 断言用）。
    pub fn structure(&self) -> Vec<(String, Vec<String>)> {
        let Some(menu) = &self.menu else {
            return Vec::new();
        };
        let title = |kind: &MenuItemKind| match kind {
            MenuItemKind::MenuItem(i) => i.text(),
            MenuItemKind::Submenu(i) => i.text(),
            MenuItemKind::Check(i) => i.text(),
            MenuItemKind::Icon(i) => i.text(),
            MenuItemKind::Predefined(i) => match i.text() {
                text if text.is_empty() => "-".to_string(),
                text => text,
            },
        };
        menu.items()
            .iter()
            .filter_map(|kind| match kind {
                MenuItemKind::Submenu(sub) => {
                    Some((sub.text(), sub.items().iter().map(title).collect()))
                }
                _ => None,
            })
            .collect()
    }
}
