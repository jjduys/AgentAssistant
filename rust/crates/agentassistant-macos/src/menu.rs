//! 右键菜单（muda，经 tray-icon 再导出）：按“分区表”构建，每个菜单项绑定一个 `fn(&mut App)` 动作。
//!
//! 每次右键弹出前由 `App::refresh_menu` 按当前状态重建。原版顺序（用户故事 4，`App.swift:127-143`）：
//! 永不睡眠三项（状态行、开关、刷新）｜展开/收起、打开最近访问文件、打开剪贴板历史｜新建、导入文件…｜
//! 打开存储目录、设置…、关于 AgentAssistant｜退出（｜为分隔线）。加菜单项：在功能模块里写分区函数
//! `fn(&App, &mut MenuBuilder)`，再插入 [`SECTIONS`] 的对应位置（任务单 06/07/10）。

use std::collections::HashMap;

use objc2_app_kit::NSMenu;
use objc2_foundation::NSString;
use tray_icon::menu::accelerator::{Accelerator, Code, Modifiers};
use tray_icon::menu::{
    ContextMenu as _, Menu, MenuEvent, MenuId, MenuItem, MenuItemKind, PredefinedMenuItem, Submenu,
};

use crate::app::{actions, App};
use crate::hotkeys::HotkeyRole;

/// 菜单动作。
pub type MenuAction = fn(&mut App);

/// 菜单分区，按显示顺序排列。
const SECTIONS: &[fn(&App, &mut MenuBuilder)] = &[
    crate::sleep_menu::section,
    shelf_section,
    crate::add_files::section,
    app_section,
    quit_section,
];

/// 已构建的右键菜单与“菜单项 → 动作”表。
#[derive(Default)]
pub struct ContextMenu {
    pub menu: Menu,
    actions: HashMap<MenuId, MenuAction>,
    /// 永不睡眠三项的句柄：睡眠状态变化时原地改属性，不重建菜单（见 `sleep_menu::sync_menu`）。
    pub sleep: Option<crate::sleep_menu::SleepItems>,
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

    /// 某个顶层菜单项（按位置）当前是否可用（e2e 断言用）。分隔线、子菜单返回 `None`。
    pub fn enabled_at(&self, index: usize) -> Option<bool> {
        match self.menu.items().get(index)? {
            MenuItemKind::MenuItem(i) => Some(i.is_enabled()),
            _ => None,
        }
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

    /// 某个顶层菜单项（按位置）的原生 NSMenuItem 提示文字（e2e 用）。输入：位置。输出：提示文字，没有为 `None`。
    pub fn tooltip_at(&self, index: usize) -> Option<String> {
        let menu = self.ns_menu();
        let item = menu.itemAtIndex(index as isize)?;
        item.toolTip().map(|t| t.to_string())
    }

    /// 给某个顶层菜单项（按位置）设置原生提示文字：muda 0.22 没有 tooltip 接口，直接取 NSMenuItem 设置。
    pub fn set_tooltip_at(&self, index: usize, tooltip: &str) {
        if let Some(item) = self.ns_menu().itemAtIndex(index as isize) {
            item.setToolTip(Some(&NSString::from_str(tooltip)));
        }
    }

    /// muda 菜单对应的原生 NSMenu（与托盘弹出的是同一个对象）。
    pub(crate) fn ns_menu(&self) -> objc2::rc::Retained<NSMenu> {
        let ptr = self.menu.ns_menu() as *mut NSMenu;
        // SAFETY: muda 的 `ns_menu()` 返回其持有的 NSMenu 裸指针（仍由 Menu 持有）；
        // 这里立刻 retain，只在主线程使用。
        unsafe { objc2::rc::Retained::retain(ptr) }.expect("muda 菜单应有 NSMenu")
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
    /// 永不睡眠三项的句柄，由 `sleep_menu::section` 登记。
    pub sleep: Option<crate::sleep_menu::SleepItems>,
}

impl MenuBuilder {
    /// 追加一个普通菜单项。输入：标题、是否可用、点击动作。输出：菜单项句柄（需要原地更新时留存）。
    pub fn item(&mut self, title: &str, enabled: bool, action: MenuAction) -> MenuItem {
        let item = MenuItem::new(title, enabled, None);
        self.actions.insert(item.id().clone(), action);
        self.menu.append(&item).expect("追加菜单项失败");
        item
    }

    /// 追加一个带快捷键显示的普通菜单项（菜单展开时显示，如 ⌘Q）。输入：标题、修饰键、按键、点击动作。
    pub fn item_with_shortcut(
        &mut self,
        title: &str,
        modifiers: Modifiers,
        key: Code,
        action: MenuAction,
    ) {
        let item = MenuItem::new(title, true, Some(Accelerator::new(modifiers, key)));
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
        sleep: None,
    };
    fill(&mut builder);
    ContextMenu {
        menu: builder.menu,
        actions: builder.actions,
        sleep: builder.sleep,
    }
}

/// 处理菜单点击事件（事件泵调用）。
pub fn pump_events(app: &mut App) {
    while let Ok(event) = MenuEvent::receiver().try_recv() {
        let action = app
            .menu
            .action_for(event.id())
            .or_else(|| app.add_files.plus_menu_action(event.id()))
            .or_else(|| app.main_menu.action_for(event.id()));
        if let Some(action) = action {
            action(app);
        }
    }
}

/// 分区：展开/收起、打开最近访问文件、打开剪贴板历史（标题带快捷键，注册失败追加“（全局快捷键不可用）”），后接分隔线。
fn shelf_section(app: &App, menu: &mut MenuBuilder) {
    let title = |name: &str, role| format!("{name}{}", app.hotkeys.menu_suffix(role));
    menu.item(
        &title("展开 / 收起挂载线", HotkeyRole::Shelf),
        true,
        actions::toggle_shelf,
    );
    menu.item(
        &title("打开最近访问文件", HotkeyRole::Latest),
        true,
        crate::editor::open_latest,
    );
    menu.item(
        &title("打开剪贴板历史", HotkeyRole::Clipboard),
        true,
        crate::clipboard_monitor::open_history,
    );
    menu.separator();
}

/// 分区：打开存储目录、设置…、关于 AgentAssistant，后接分隔线。
fn app_section(_app: &App, menu: &mut MenuBuilder) {
    menu.item("打开存储目录", true, actions::reveal_store);
    menu.item("设置…", true, crate::settings_window::open);
    menu.item("关于 AgentAssistant", true, crate::about::show);
    menu.separator();
}

/// 末尾分区：退出（显示 ⌘Q）。
fn quit_section(_app: &App, menu: &mut MenuBuilder) {
    menu.item_with_shortcut(
        "退出 AgentAssistant",
        Modifiers::META,
        Code::KeyQ,
        actions::quit,
    );
}
