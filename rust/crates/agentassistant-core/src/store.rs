//! 托管文件存储（Store）：存储目录的打开、列举与读写（规格“核心 crate 的模块与接口”第 2 条）。
//!
//! 任务单 01 只实现“打开（不存在则创建）”与“列出文件名”；访问记录、近期文件、导入、
//! 新建、保存、读取文本、移出等由任务单 02/03/04 在本文件补全。

use std::fs;
use std::path::{Path, PathBuf};

use crate::assistant::OpenContext;
use crate::error::{CoreError, CoreResult};

/// 存储目录句柄。
#[derive(Debug)]
pub struct Store {
    dir: PathBuf,
}

impl Store {
    /// 打开存储目录，不存在则连同中间目录一起创建。
    /// 输入：打开上下文（取数据根）。输出：存储句柄；无法创建时返回带“存储目录”字样的错误。
    pub(crate) fn open(ctx: &OpenContext<'_>) -> CoreResult<Self> {
        let dir = ctx.root.files_dir();
        fs::create_dir_all(&dir)
            .map_err(|e| CoreError::io(format!("无法创建存储目录 {}", dir.display()), e))?;
        Ok(Self { dir })
    }

    /// 存储目录路径。
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// 列出存储目录中的可见常规文件名（跳过隐藏文件与子目录），按文件名升序。
    /// 任务单 02 会改为“受支持扩展名 + 按访问时间排序”。
    pub fn file_names(&self) -> CoreResult<Vec<String>> {
        let entries = fs::read_dir(&self.dir)
            .map_err(|e| CoreError::io(format!("无法读取存储目录 {}", self.dir.display()), e))?;
        let mut names = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|e| CoreError::io("无法读取存储目录条目", e))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_file = entry.file_type().map(|t| t.is_file()).unwrap_or(false);
            if is_file && !name.starts_with('.') {
                names.push(name);
            }
        }
        names.sort();
        Ok(names)
    }
}
