//! 门面·截图接收（任务单 09）：截图会话、扫描、剪贴板变化、状态文案。
//!
//! 外壳把系统事件（截图工具启动/激活、工具栏出现消失、定时器、剪贴板）翻译成本文件的方法；
//! 成功导入的截图成为吊栏上最新的一张，方法返回其文件名，外壳据此展开吊栏。

use std::time::UNIX_EPOCH;

use super::Assistant;
use crate::ports::ClipboardSnapshot;
use crate::screenshot::{ImportRequest, SessionRequest};

impl Assistant {
    /// 截图监听状态文案（“关于”显示）。
    pub fn screenshot_status(&self) -> &str {
        self.screenshot.status()
    }

    /// 是否处于截图会话中。
    pub fn screenshot_session_active(&self) -> bool {
        self.screenshot.session_active()
    }

    /// 开始截图会话（截图工具启动/激活、快捷键等）。
    pub fn begin_screenshot_session(&mut self, request: SessionRequest) {
        let now = self.ports.clock.now();
        self.screenshot
            .begin(&*self.ports.screenshots, now, request);
    }

    /// 取消截图会话。
    pub fn cancel_screenshot_session(&mut self) {
        self.screenshot.cancel();
    }

    /// 截图工具栏窗口出现或消失：出现即开始默认会话，消失则把截止时间压到至多 30 秒后。
    pub fn screenshot_toolbar_changed(&mut self, visible: bool) {
        let now = self.ports.clock.now();
        if self.screenshot.toolbar_changed(visible, now) {
            self.begin_screenshot_session(SessionRequest::default());
        }
    }

    /// 定时扫描。输出：本次导入成功的托管文件名。
    pub fn screenshot_scan(&mut self) -> Option<String> {
        let now = self.ports.clock.now();
        let mut imported = None;
        let store = &mut self.store;
        self.screenshot.scan(
            &*self.ports.screenshots,
            &*self.ports.images,
            now,
            &mut |req| import_into(store, now, req, &mut imported),
        );
        imported
    }

    /// 收到一次剪贴板变化（外壳已把 HEIC/TIFF 转成 PNG）。输出：导入成功的托管文件名。
    pub fn screenshot_clipboard_changed(&mut self, snapshot: &ClipboardSnapshot) -> Option<String> {
        let now = self.ports.clock.now();
        let mut imported = None;
        let store = &mut self.store;
        self.screenshot.receive_clipboard(
            &*self.ports.screenshots,
            &*self.ports.images,
            now,
            snapshot,
            &mut |req| import_into(store, now, req, &mut imported),
        );
        imported
    }
}

/// 执行导入：文件走复制导入；剪贴板图片存为 `截图-<Unix秒>.png`。
fn import_into(
    store: &mut crate::store::Store,
    now: std::time::SystemTime,
    req: ImportRequest<'_>,
    imported: &mut Option<String>,
) -> bool {
    let result = match req {
        ImportRequest::File(path) => store.import_file(path, now),
        ImportRequest::ClipboardPng(png) => {
            let secs = now.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
            store.create(&format!("截图-{secs}.png"), png, now)
        }
    };
    match result {
        Ok(name) => {
            *imported = Some(name);
            true
        }
        Err(_) => false,
    }
}
