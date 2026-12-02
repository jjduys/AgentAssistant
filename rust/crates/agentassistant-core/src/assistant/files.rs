//! 门面·添加文件（任务单 03）：粘贴、拖入、导入、新建。
//!
//! 外壳把剪贴板/拖放内容整理成 [`PasteContent`]（TIFF 由外壳先转成 PNG），再调用本文件的方法；
//! 成功添加的文件访问时间记为当前时钟，因此立刻成为吊栏上最新的一张。

use std::path::PathBuf;
use std::time::UNIX_EPOCH;

use super::Assistant;
use crate::documents::{
    local_stamp, new_document_file_name, new_document_initial_content, NEW_DOCUMENT_EXTENSIONS,
};
use crate::error::{CoreError, CoreResult};

/// 剪贴板或拖放里与添加文件有关的内容快照。
#[derive(Debug, Clone, Default)]
pub struct PasteContent {
    /// 文件 URL 对应的本地路径（仅 file URL）。
    pub file_paths: Vec<PathBuf>,
    /// PNG 图片数据。
    pub png: Option<Vec<u8>>,
    /// 已由外壳从 TIFF 转成的 PNG 数据（只在没有 PNG 数据时才有意义）。
    pub tiff_as_png: Option<Vec<u8>>,
    /// 文字。
    pub text: Option<String>,
}

/// 一次添加的结果：成功添加的托管文件名与失败文案。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AddReport {
    /// 新增的托管文件名（按添加顺序）。
    pub added: Vec<String>,
    /// 失败文案，每个失败一条。
    pub errors: Vec<String>,
}

impl AddReport {
    /// 合并后的错误文案：多条以换行连接；没有错误为 `None`。
    pub fn error_message(&self) -> Option<String> {
        (!self.errors.is_empty()).then(|| self.errors.join("\n"))
    }
}

/// 剪贴板里什么都挂不上时的提示。
pub const NOTHING_TO_ADD_MESSAGE: &str = "剪贴板中没有可挂载的文件、图片或文字。";

impl Assistant {
    /// 导入文件（导入面板、拖入文件、“用此应用打开”共用）：逐个复制进存储目录，原文件保留。
    /// 输入：本地文件路径。输出：新增文件名与逐个失败的文案（不支持的文件为“不支持这个文件：<名>”）。
    pub fn import_files(&mut self, paths: &[PathBuf]) -> AddReport {
        let mut report = AddReport::default();
        for path in paths {
            let at = self.ports.clock.now();
            match self.store.import_file(path, at) {
                Ok(name) => report.added.push(name),
                Err(error) => report.errors.push(error.to_string()),
            }
        }
        report
    }

    /// 粘贴或拖入：按优先级选一个分支——文件 URL（导入）→ PNG（`截图-<戳>.png`）→
    /// TIFF 转出的 PNG（同名）→ 文字（`便签-<戳>.md`）→ 错误“剪贴板中没有可挂载的文件、图片或文字。”。
    /// 输入：内容快照。输出：添加结果。
    pub fn paste(&mut self, content: PasteContent) -> AddReport {
        if !content.file_paths.is_empty() {
            return self.import_files(&content.file_paths);
        }
        let mut report = AddReport::default();
        match self.paste_non_file(&content) {
            Ok(name) => report.added.push(name),
            Err(error) => report.errors.push(error.to_string()),
        }
        report
    }

    fn paste_non_file(&mut self, content: &PasteContent) -> CoreResult<String> {
        let at = self.ports.clock.now();
        let secs = at.duration_since(UNIX_EPOCH).map_or_else(
            |e| -(i64::try_from(e.duration().as_secs()).unwrap_or(0)),
            |d| i64::try_from(d.as_secs()).unwrap_or(0),
        );
        let stamp = local_stamp(secs, self.ports.clock.utc_offset_secs(at));
        let image = content.png.as_ref().or(content.tiff_as_png.as_ref());
        if let Some(png) = image {
            self.store.create(&format!("截图-{stamp}.png"), png, at)
        } else if let Some(text) = &content.text {
            self.store.create_pasted_text(text, &stamp, at)
        } else {
            Err(CoreError::user(NOTHING_TO_ADD_MESSAGE))
        }
    }

    /// 新建文档：按名称规则与初始内容写入存储目录，成为最新。
    /// 输入：用户输入的名称（可空）、扩展名（md/txt/json/xml/csv）。输出：实际文件名（重名会避让）。
    pub fn create_document(&mut self, input_name: &str, ext: &str) -> CoreResult<String> {
        if !NEW_DOCUMENT_EXTENSIONS.contains(&ext) {
            return Err(CoreError::user(format!("不支持新建这种文档：{ext}")));
        }
        let at = self.ports.clock.now();
        let name = new_document_file_name(input_name, ext);
        // 以“.”开头会写出隐藏文件：打开失败且永不在吊栏出现。原版有同样问题，这里在写盘前拒绝。
        if name.starts_with('.') {
            return Err(CoreError::user("文档名称不能以“.”开头"));
        }
        self.store
            .create(&name, new_document_initial_content(ext).as_bytes(), at)
    }
}
