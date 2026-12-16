//! 同一窗口里的源码和只读视图。保存始终使用原有 NSTextView。
use super::{with_app, EditorWindow};
use crate::preview::{self, Preview};
use objc2::{rc::Retained, sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSAutoresizingMaskOptions as Mask, NSButton, NSScrollView};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

type Builder = fn(MainThreadMarker, &str) -> Result<Preview, String>;

pub(super) struct Reader {
    source: Retained<NSScrollView>,
    button: Retained<NSButton>,
    title: &'static str,
    build: Builder,
    active: Option<Preview>,
}

impl EditorWindow {
    pub(super) fn install_reader(&mut self, name: &str) {
        let Some((_, ext)) = name.rsplit_once('.') else {
            return;
        };
        let (title, build): (_, Builder) = match ext.to_ascii_lowercase().as_str() {
            "md" | "markdown" => ("预览", preview::markdown::build),
            "csv" => ("表格", preview::csv::build),
            "json" => ("树形", preview::json::build),
            _ => return,
        };
        let Some(text) = &self.text else { return };
        let Some(source) = text.enclosingScrollView() else {
            return;
        };
        let Some(root) = self.window.contentView() else {
            return;
        };
        // SAFETY: 窗口持有代理，代理实现 toggleReading:。
        let button = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(title),
                Some(&self._delegate),
                Some(sel!(toggleReading:)),
                self.window.mtm(),
            )
        };
        let mut frame = source.frame();
        let top = frame.origin.y + frame.size.height;
        frame.origin.y = 36.;
        frame.size.height = top - 36.;
        source.setFrame(frame);
        button.setFrame(NSRect::new(NSPoint::new(10., 3.), NSSize::new(100., 30.)));
        root.addSubview(&button);
        let mut status = self.status.frame();
        status.origin = NSPoint::new(118., 10.);
        status.size.width = frame.size.width - 134.;
        self.status.setFrame(status);
        self.reader = Some(Reader {
            source,
            button,
            title,
            build,
            active: None,
        });
        if title != "预览" && text.string().length() != 0 {
            self.render_reader();
        }
    }

    pub(super) fn render_reader(&mut self) {
        let Some(reader) = &mut self.reader else {
            return;
        };
        let Some(text) = &self.text else { return };
        let result = (reader.build)(self.window.mtm(), &text.string().to_string());
        let Some(root) = self.window.contentView() else {
            return;
        };
        if let Some(old) = reader.active.take() {
            old.view.removeFromSuperview();
        }
        match result {
            Ok(preview) => {
                preview.view.setFrame(reader.source.frame());
                preview
                    .view
                    .setAutoresizingMask(Mask::ViewWidthSizable | Mask::ViewHeightSizable);
                root.addSubview(&preview.view);
                reader.source.setHidden(true);
                reader.button.setTitle(&NSString::from_str("编辑源码"));
                if let Some(doc) = preview
                    .view
                    .downcast_ref::<NSScrollView>()
                    .and_then(|s| s.documentView())
                {
                    self.window.makeFirstResponder(Some(&doc));
                }
                reader.active = Some(preview);
                if !self.dirty {
                    self.set_status("只读 · 切换到源码可编辑", false);
                }
            }
            Err(error) => {
                reader.source.setHidden(false);
                reader.button.setTitle(&NSString::from_str(reader.title));
                self.window.makeFirstResponder(Some(text));
                self.set_status(&format!("已保留源码 · {error}"), true);
            }
        }
    }

    pub(super) fn reading(&self) -> bool {
        self.reader.as_ref().is_some_and(|r| r.active.is_some())
    }
}

pub(super) fn toggle(name: &str) {
    with_app(|app| {
        let Some(entry) = app.editors.windows.get_mut(name) else {
            return;
        };
        if entry.composing() {
            entry.set_status("请先完成输入法组字", false);
            return;
        }
        let Some(reader) = &mut entry.reader else {
            return;
        };
        if let Some(preview) = reader.active.take() {
            preview.view.removeFromSuperview();
            reader.source.setHidden(false);
            reader.button.setTitle(&NSString::from_str(reader.title));
            if let Some(text) = &entry.text {
                entry.window.makeFirstResponder(Some(text));
            }
            if !entry.dirty {
                entry.set_status("源码 · UTF-8", false);
            }
        } else {
            entry.render_reader();
        }
    });
}

#[cfg(feature = "e2e")]
impl super::Editors {
    pub fn reader_button(&self, name: &str) -> Option<Retained<NSButton>> {
        Some(self.windows.get(name)?.reader.as_ref()?.button.clone())
    }
    pub fn reader_document(&self, name: &str) -> Option<Retained<objc2_app_kit::NSView>> {
        let reader = self.windows.get(name)?.reader.as_ref()?;
        let active = reader.active.as_ref()?;
        if !reader.source.isHidden() || active.view.isHidden() || active.view.window().is_none() {
            return None;
        }
        active.view.downcast_ref::<NSScrollView>()?.documentView()
    }
}
