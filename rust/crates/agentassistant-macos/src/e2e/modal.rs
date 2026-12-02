//! e2e 场景·模态期间事件泵（审查问题：定时器只在默认模式、模态在 `with_app` 借用内运行）。
//!
//! 真实弹出一个错误对话框（`runModal` 进入模态运行循环），由 common 模式的探针定时器驱动断言：
//! 模态显示期间写入命名剪贴板的文字仍被剪贴板监视器（事件泵 tick）记录。
//! 若定时器只在默认模式，或模态在借用内运行，这条断言都会失败。对话框约 0.5 秒后自动关闭。

use std::cell::Cell;
use std::rc::Rc;

use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
use objc2_foundation::NSString;

use super::{ensure, E2e, E2eResult};
use crate::dialogs;

const TEXT: &str = "模态期间写入的文字";

pub fn run(e: &mut E2e) -> E2eResult {
    let result = scenario(e);
    dialogs::set_modal_probe(None);
    dialogs::set_interactive(false);
    e.app(|app| app.clipboard.use_pasteboard(None));
    let _ = e.clear_files();
    result
}

fn scenario(e: &mut E2e) -> E2eResult {
    e.clear_files()?;
    let pb = NSPasteboard::pasteboardWithUniqueName();
    pb.clearContents();
    e.app(|app| app.clipboard.use_pasteboard(Some(pb.clone())));
    e.spin(0.7); // 让监视器取到基线

    // 探针：第 1 次写剪贴板；之后每次检查是否已被 tick 记录；记录到或超时（约 4 秒）即结束。
    let outcome: Rc<Cell<Option<bool>>> = Rc::new(Cell::new(None));
    let calls = Rc::new(Cell::new(0u32));
    {
        let (outcome, calls, pb) = (outcome.clone(), calls.clone(), pb.clone());
        dialogs::set_modal_probe(Some(Box::new(move || {
            calls.set(calls.get() + 1);
            if calls.get() == 1 {
                pb.clearContents();
                pb.setString_forType(&NSString::from_str(TEXT), unsafe { NSPasteboardTypeString });
                return false;
            }
            let recorded = crate::app::with_app(|app| {
                app.assistant
                    .clipboard_entries()
                    .iter()
                    .any(|x| x.text == TEXT)
            });
            match recorded {
                Some(true) => {
                    outcome.set(Some(true));
                    true
                }
                _ if calls.get() > 40 => {
                    outcome.set(Some(false));
                    true
                }
                _ => false,
            }
        })));
    }
    dialogs::set_interactive(true);
    e.app(|app| dialogs::show_error(app.mtm, "e2e 模态探针"));
    ensure!(
        e.wait_until(10.0, |_| outcome.get().is_some()),
        "模态对话框没有被显示或没有结束"
    );
    ensure!(
        outcome.get() == Some(true),
        "模态对话框显示期间，事件泵 tick 没有继续运行（剪贴板文字未被记录）"
    );
    Ok(())
}
