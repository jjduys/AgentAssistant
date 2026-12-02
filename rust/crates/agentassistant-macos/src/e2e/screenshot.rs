//! e2e 场景·截图接收（任务单 09，隔离目录模式）：只监视隔离数据根下的 `ScreenshotsIn`，
//! 不挂系统通知、不查窗口、不碰剪贴板。验证：空闲与会话外不导入、普通命名图片不导入、
//! 会话内恰导入一张并展开吊栏、删副本后改名同图不重复、状态文案。
//! 图片解码走真实 AppKit 图片接口。

use super::{ensure, E2e, E2eResult};
use crate::app::actions;
use crate::screenshot_source::e2e_watch_dir;
use agentassistant_core::screenshot::SessionRequest;

/// 1×1 透明 PNG。
const TINY_PNG: [u8; 70] = [
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0xDA, 0x63, 0x64, 0x60, 0xF8, 0x5F,
    0x0F, 0x00, 0x02, 0x87, 0x01, 0x80, 0xEB, 0x47, 0xBA, 0x92, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

pub fn run(e: &mut E2e) -> E2eResult {
    let dir = e2e_watch_dir(e.root());
    std::fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
    let write = |name: &str| {
        std::fs::write(dir.join(name), TINY_PNG).map_err(|err| format!("写入 {name} 失败：{err}"))
    };
    let stored = |name: &str| e.root().files_dir().join(name).exists();

    // 空闲与会话外：历史图片、会话外新图都不导入。
    write("截图-history.png")?;
    e.spin(0.3);
    write("截图-outside-session.png")?;
    e.spin(0.8);
    ensure!(
        !stored("截图-history.png") && !stored("截图-outside-session.png"),
        "空闲时不应导入任何截图"
    );
    let idle = e.app(|app| app.assistant.screenshot_status().to_string());
    ensure!(
        idle == "等待截图操作；历史图片不会自动导入",
        "空闲状态文案不对：{idle}"
    );

    // 冻结受控时钟：稳定等待靠推进时钟，不真实等待。
    e.freeze_clock();
    // 会话内：普通命名图片不导入，截图命名图片恰导入一张。
    e.app(|app| {
        app.assistant
            .begin_screenshot_session(SessionRequest::default())
    });
    ensure!(
        e.app(|app| app.assistant.screenshot_status() == "等待本次截图保存为文件"),
        "会话开始后应等待文件"
    );
    write("ordinary-image.png")?;
    settle(e, 1.2);
    ensure!(!stored("ordinary-image.png"), "普通命名图片不应被当作截图");
    write("截图-current-session.png")?;
    ensure!(
        {
            settle(e, 1.2);
            e.wait_until(2.0, |_| stored("截图-current-session.png"))
        },
        "会话内的截图应被导入；状态：{}",
        e.app(|app| app.assistant.screenshot_status().to_string())
    );
    ensure!(
        e.app(|app| app.assistant.screenshot_status() == "已挂载本次截图"),
        "导入后状态应为“已挂载本次截图”"
    );
    ensure!(
        e.wait_until(2.0, |app| app
            .shelf
            .card_titles()
            .contains(&"截图-current-session.png".to_string())),
        "吊栏上应出现导入的截图卡片"
    );

    // 删副本后新会话里改名的同一张图不再导入（账本去重）。
    std::fs::remove_file(e.root().files_dir().join("截图-current-session.png"))
        .map_err(|err| err.to_string())?;
    e.app(|app| {
        app.assistant
            .begin_screenshot_session(SessionRequest::default())
    });
    write("截图-renamed-copy.png")?;
    e.spin(2.5);
    ensure!(
        !stored("截图-renamed-copy.png"),
        "删除副本后同图改名不应重复导入"
    );

    e.app(|app| {
        app.assistant.cancel_screenshot_session();
        actions::hide_shelf(app);
    });
    e.resume_clock();
    Ok(())
}

/// 让事件泵先看到文件，再把受控时钟推进 `seconds` 秒，最后再给事件泵一次扫描机会。
fn settle(e: &E2e, seconds: f64) {
    e.spin(0.3);
    e.advance_clock(seconds);
    e.spin(0.3);
}
