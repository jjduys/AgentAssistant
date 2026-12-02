//! 右键菜单（muda，经 tray-icon 再导出）：按“分区表”构建，每个菜单项绑定一个 `fn(&mut App)` 动作。
//!
//! 每次右键弹出前由 `App::refresh_menu` 按当前状态重建。原版顺序（用户故事 4）：
//! 永不睡眠三项 → 展开/收起、打开最近访问文件、打开剪贴板历史 → 新建、导入文件… →
//! 打开存储目录、设置…、关于 → 退出。加菜单项：在功能模块里写分区函数
//! `fn(&App, &mut MenuBuilder)`，再插入 [`SECTIONS`] 的对应位置（任务单 06/07/10）。

use std::collections::HashMap;

use tray_icon::menu::{
    Menu, MenuEvent, MenuId, MenuItem, MenuItemKind, PredefinedMenuItem, Submenu,
};

use crate::app::{actions, App};

/// 菜单动作。
pub type MenuAction = fn(&mut App);

/// 菜单分区，按显示顺序排列。
const SECTIONS: &[fn(&App, &mut MenuBuilder)] = &[
    crate::sleep_menu::section,
    crate::clipboard_monitor::section,
    crate::add_files::section,
    crate::settings_window::section,
    quit_section,
];

/// 已构建的右键菜单与“菜单项 → 动作”表。
#[derive(Default)]
pub struct ContextMenu {
    pub menu: Menu,
    actions: HashMap<MenuId, MenuAction>,
}

impl ContextMenu {
    /// 顶层菜单项标题，分隔线记为 `"-"`（e2e 断言菜单结构用）。
    pub fn titles(&self) -> Vec<String> {
        self.menu
            .items()
            .iter()
            .map(|item| match item {
                MenuItemKind::MenuItem(i) => i.text(),
                MenuItemKind::Submenu(i) => i.text(),
                MenuItemKind::Check(i) => i.text(),
                MenuItemKind::Icon(i) => i.text(),
                MenuItemKind::Predefined(_) => "-".to_string(),
            })
            .collect()
    }

    /// 某个子菜单的子项标题（e2e 断言菜单结构用）。输入：子菜单标题。输出：子项标题，找不到为空。
    pub fn submenu_titles(&self, submenu: &str) -> Vec<String> {
        self.find_submenu(submenu)
            .map(|sub| {
                sub.items()
                    .iter()
                    .map(|item| match item {
                        MenuItemKind::MenuItem(i) => i.text(),
                        MenuItemKind::Submenu(i) => i.text(),
                        MenuItemKind::Check(i) => i.text(),
                        MenuItemKind::Icon(i) => i.text(),
                        MenuItemKind::Predefined(_) => "-".to_string(),
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// 按“子菜单标题 + 子项标题”取动作（e2e 借此“点击”子菜单项）。
    pub fn submenu_action(&self, submenu: &str, item: &str) -> Option<MenuAction> {
        self.find_submenu(submenu)?
            .items()
            .iter()
            .find_map(|kind| match kind {
                MenuItemKind::MenuItem(i) if i.text() == item => self.action_for(i.id()),
                _ => None,
            })
    }

    fn find_submenu(&self, title: &str) -> Option<Submenu> {
        self.menu.items().into_iter().find_map(|kind| match kind {
            MenuItemKind::Submenu(s) if s.text() == title => Some(s),
            _ => None,
        })
    }

    /// 按顶层菜单项标题取动作（e2e 借此“点击”菜单项）。输入：菜单项标题（不含快捷键后缀的完整标题）。
    pub fn action_by_title(&self, title: &str) -> Option<MenuAction> {
        self.menu.items().iter().find_map(|kind| match kind {
            MenuItemKind::MenuItem(i) if i.text() == title => self.action_for(i.id()),
            _ => None,
        })
    }

    /// 按菜单项 ID 取动作（e2e 可借此“点击”菜单项）。
    pub fn action_for(&self, id: &MenuId) -> Option<MenuAction> {
        self.actions.get(id).copied()
    }
}

/// 构建期的菜单写入器。
pub struct MenuBuilder {
    menu: Menu,
    actions: HashMap<MenuId, MenuAction>,
}

impl MenuBuilder {
    /// 追加一个普通菜单项。输入：标题、是否可用、点击动作。
    pub fn item(&mut self, title: &str, enabled: bool, action: MenuAction) {
        let item = MenuItem::new(title, enabled, None);
        self.actions.insert(item.id().clone(), action);
        self.menu.append(&item).expect("追加菜单项失败");
    }

    /// 追加一个子菜单，子项都可用。输入：子菜单标题、(子项标题, 点击动作) 列表。
    pub fn submenu(&mut self, title: &str, items: &[(String, MenuAction)]) {
        let submenu = Submenu::new(title, true);
        for (item_title, action) in items {
            let item = MenuItem::new(item_title, true, None);
            self.actions.insert(item.id().clone(), *action);
            submenu.append(&item).expect("追加子菜单项失败");
        }
        self.menu.append(&submenu).expect("追加子菜单失败");
    }

    /// 追加分隔线。
    pub fn separator(&mut self) {
        self.menu
            .append(&PredefinedMenuItem::separator())
            .expect("追加分隔线失败");
    }
}

/// 按分区表构建右键菜单。
pub fn build(app: &App) -> ContextMenu {
    build_with(|builder| {
        for section in SECTIONS {
            section(app, builder);
        }
    })
}

/// 用自定义内容构建一个独立菜单（如吊栏“＋”按钮菜单）。输入：往写入器里加菜单项的函数。
pub fn build_with(fill: impl FnOnce(&mut MenuBuilder)) -> ContextMenu {
    let mut builder = MenuBuilder {
        menu: Menu::new(),
        actions: HashMap::new(),
    };
    fill(&mut builder);
    ContextMenu {
        menu: builder.menu,
        actions: builder.actions,
    }
}

/// 处理菜单点击事件（事件泵调用）。
pub fn pump_events(app: &mut App) {
    while let Ok(event) = MenuEvent::receiver().try_recv() {
        let action = app
            .menu
            .action_for(event.id())
            .or_else(|| app.add_files.plus_menu_action(event.id()));
        if let Some(action) = action {
            action(app);
        }
    }
}

/// 末尾分区：退出。
fn quit_section(_app: &App, menu: &mut MenuBuilder) {
    menu.item("退出 AgentAssistant", true, actions::quit);
}
