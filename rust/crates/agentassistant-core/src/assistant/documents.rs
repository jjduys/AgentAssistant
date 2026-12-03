//! 门面·打开、保存、移出、最近文件（任务单 04）。
//!
//! 外壳的编辑 / 预览窗口只通过这里读写托管文件：
//! - 打开：返回“文本内容”或“图片路径”，并记录访问（成为最新）；
//! - 保存：UTF-8 原子写入并记录访问；
//! - 重新读取：只读，不改访问记录（热重载用）；
//! - 移出：经回收站接口，不改访问记录；
//! - 最近文件：不受 3 天窗口限制，没有文件时返回 `None`（外壳据此展开吊栏）。

use std::path::PathBuf;

use super::Assistant;
use crate::error::{CoreError, CoreResult};

/// 打开一个托管文件得到的目标：外壳据此决定建文本编辑窗口还是图片预览窗口。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenTarget {
    /// 文本类文件：已按 UTF-8（或带 BOM 的 UTF-16）解码的全文。
    Text {
        name: String,
        path: PathBuf,
        text: String,
    },
    /// 图片文件：只给路径，由外壳加载。
    Image { name: String, path: PathBuf },
}

impl OpenTarget {
    /// 文件名。
    pub fn name(&self) -> &str {
        match self {
            OpenTarget::Text { name, .. } | OpenTarget::Image { name, .. } => name,
        }
    }

    /// 文件完整路径。
    pub fn path(&self) -> &PathBuf {
        match self {
            OpenTarget::Text { path, .. } | OpenTarget::Image { path, .. } => path,
        }
    }
}

impl Assistant {
    /// 校验文件名只是存储目录里的一个普通名字（不含目录部分、非隐藏）。
    fn checked_name(name: &str) -> CoreResult<&str> {
        let plain = !name.is_empty() && !name.starts_with('.') && !name.contains(['/', '\\']);
        if plain {
            Ok(name)
        } else {
            Err(CoreError::user(format!("不支持这个文件：{name}")))
        }
    }

    /// 打开托管文件并记录访问。
    /// 输入：文件名。输出：文本（含全文）或图片（路径）目标；
    /// 编码不支持时返回“文件不是 UTF-8 或带 BOM 的 UTF-16 文本。请转换编码后导入。”且不记录访问。
    pub fn open_file(&mut self, name: &str) -> CoreResult<OpenTarget> {
        let target = self.open_file_without_access(name)?;
        let now = self.ports.clock.now();
        self.store.record_access(target.name(), now)?;
        Ok(target)
    }

    /// 打开托管文件但不记录访问（单击卡片时随之打开的其余可见文件用，访问时间与吊栏顺序保持不变）。
    /// 输入与输出、校验和失败文案同 [`Assistant::open_file`]。
    pub fn open_file_without_access(&mut self, name: &str) -> CoreResult<OpenTarget> {
        let name = Self::checked_name(name)?;
        let path = self.store.path_of(name);
        let is_image = crate::store::IMAGE_EXTENSIONS.contains(
            &name
                .rsplit_once('.')
                .map_or(String::new(), |(_, e)| e.to_lowercase())
                .as_str(),
        );
        Ok(if is_image {
            if !path.is_file() {
                return Err(CoreError::user(format!("找不到文件：{name}")));
            }
            OpenTarget::Image {
                name: name.to_string(),
                path,
            }
        } else {
            OpenTarget::Text {
                name: name.to_string(),
                text: self.store.read_text(name)?,
                path,
            }
        })
    }

    /// 打开最近访问的文件（不受 3 天窗口限制）。
    /// 输出：`None` 表示存储目录里没有托管文件，外壳应展开吊栏。
    pub fn open_latest_file(&mut self) -> CoreResult<Option<OpenTarget>> {
        match self.store.latest_file()? {
            Some(file) => self.open_file(&file.name).map(Some),
            None => Ok(None),
        }
    }

    /// 把文件记为刚被访问（编辑窗口成为前台、卡片拖出被接收），时间取时钟当前时刻。
    pub fn touch_file(&mut self, name: &str) -> CoreResult<()> {
        let name = Self::checked_name(name)?;
        let now = self.ports.clock.now();
        self.store.record_access(name, now)
    }

    /// 保存文本：UTF-8（无 BOM）原子写入，并把该文件记为刚访问。
    pub fn save_text(&mut self, name: &str, text: &str) -> CoreResult<()> {
        let name = Self::checked_name(name)?;
        let now = self.ports.clock.now();
        self.store.save_text(name, text, now)
    }

    /// 重新读取文本，不改访问记录（编辑窗口无未保存改动时的热重载）。
    pub fn reload_text(&self, name: &str) -> CoreResult<String> {
        self.store.read_text(Self::checked_name(name)?)
    }

    /// 移出托管文件：交给回收站接口；不改访问记录。
    /// 失败（文件缺失、回收站报错）时返回错误，文件保持原状。
    /// 移出剪贴板历史文件成功后同时清空其隐藏记录，复制过的内容不会被后续写入“复活”。
    pub fn remove_file(&mut self, name: &str) -> CoreResult<()> {
        let name = Self::checked_name(name)?;
        let path = self.store.path_of(name);
        self.ports
            .trash
            .move_to_trash(&path)
            .map_err(|e| CoreError::io(format!("无法把 {name} 移到废纸篓"), e))?;
        if name == crate::store::CLIPBOARD_HISTORY_FILE_NAME {
            self.clipboard.clear()?;
        }
        Ok(())
    }
}
