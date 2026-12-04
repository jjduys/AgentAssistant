//! 门面·关于信息（任务单 10）：组装“关于”对话框的标题与正文。
//!
//! 文案对照原版 `App.swift:250-272`；标题另带“Rust 版”标识。外壳只负责取版本号/构建号
//! （来自 Info.plist）与快捷键注册状态，并把结果画成窗口。

use super::Assistant;

/// 三个全局快捷键当前是否注册成功（设置窗口打开期间为全部不可用）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HotkeyAvailability {
    /// 展开 / 收起。
    pub shelf: bool,
    /// 打开最近文件。
    pub latest: bool,
    /// 打开剪贴板历史。
    pub clipboard: bool,
}

/// “关于”对话框内容。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AboutInfo {
    /// 标题：`AgentAssistant（Rust 版）<版本>（构建 <构建号>）`。
    pub title: String,
    /// 正文：触发角、三个快捷键与可用状态、剪贴板记录状态、截图监听状态、存储目录。
    pub body: String,
}

const UNAVAILABLE: &str = "不可用（设置中暂停，或已被占用）";

fn status(available: bool) -> &'static str {
    if available {
        "可用"
    } else {
        UNAVAILABLE
    }
}

impl Assistant {
    /// 组装“关于”内容。输入：版本号、构建号、三个快捷键的注册状态。输出：标题与正文。
    pub fn about_info(&self, version: &str, build: &str, hotkeys: HotkeyAvailability) -> AboutInfo {
        let s = self.settings();
        let recording = if s.records_clipboard {
            format!("已开启，保留 {} 天", s.clipboard_retention_days)
        } else {
            "已关闭".to_string()
        };
        let body = format!(
            "临时编辑中心\n\n\
             鼠标移入屏幕{corner}展开吊栏。\n停留时保持显示，离开后 3 秒收起。\n\n\
             展开 / 收起：{shelf} · {shelf_status}\n\
             打开最近文件：{latest} · {latest_status}\n\
             剪贴板历史：{clip} · {clip_status}（记录{recording}）\n\
             可在设置中修改快捷键和触发位置。\n\n\
             截图监听：{screenshot}\n\n\
             存储目录：{dir}",
            corner = s.trigger_corner.title(),
            shelf = s.shelf_shortcut.display(),
            shelf_status = status(hotkeys.shelf),
            latest = s.latest_shortcut.display(),
            latest_status = status(hotkeys.latest),
            clip = s.clipboard_shortcut.display(),
            clip_status = status(hotkeys.clipboard),
            screenshot = self.screenshot_status(),
            dir = self.root.files_dir().display(),
        );
        AboutInfo {
            title: format!("AgentAssistant（Rust 版）{version}（构建 {build}）"),
            body,
        }
    }
}
