//! 设置：快捷键模型、触发角、保留天数与 settings.json 持久化（任务单 08）。
//!
//! 持久化格式与 Swift 版 `UserDefaults` 键 `TCenter.settings` 的 JSON 值完全一致：
//! `{"shelfShortcut":{"keyCode":49,"modifiers":6144,"keyLabel":"Space"},"latestShortcut":…,
//! "triggerCorner":"topLeft","clipboardShortcut":…,"recordsClipboard":true,"clipboardRetentionDays":3}`。
//! 加载规则（解码失败回落、迁移缺键、冲突回落、⌃⌥⇧V 让位、天数夹取）照搬原版 `AppSettings.load`。

use std::path::PathBuf;

use serde_json::{json, Map, Value};

use crate::assistant::OpenContext;
use crate::error::{CoreError, CoreResult};
use crate::shelf_policy::TriggerCorner;
use crate::store::atomic_write;

/// Carbon 修饰位：Control。
pub const MOD_CONTROL: u32 = 4096;
/// Carbon 修饰位：Option。
pub const MOD_OPTION: u32 = 2048;
/// Carbon 修饰位：Shift。
pub const MOD_SHIFT: u32 = 512;
/// Carbon 修饰位：Command。
pub const MOD_COMMAND: u32 = 256;

/// 保留天数候选（下拉里的选项；当前值不在其中时并入，见 [`retention_options`]）。
pub const RETENTION_CHOICES: [u32; 7] = [1, 2, 3, 5, 7, 14, 30];

/// 快捷键：Carbon 键码 + Carbon 修饰位 + 显示用键名。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyboardShortcut {
    pub key_code: u32,
    pub modifiers: u32,
    pub key_label: String,
}

impl KeyboardShortcut {
    fn make(key_code: u32, modifiers: u32, label: &str) -> Self {
        Self {
            key_code,
            modifiers,
            key_label: label.to_string(),
        }
    }

    /// 默认“展开 / 收起吊栏”：⌃⌥Space。
    pub fn shelf() -> Self {
        Self::make(49, MOD_CONTROL | MOD_OPTION, "Space")
    }

    /// 默认“打开最近访问文件”：⌃⌥Return。
    pub fn latest() -> Self {
        Self::make(36, MOD_CONTROL | MOD_OPTION, "Return")
    }

    /// 默认“打开剪贴板历史”：⌃⌥V。
    pub fn clipboard() -> Self {
        Self::make(9, MOD_CONTROL | MOD_OPTION, "V")
    }

    /// 键码与修饰位相同（键名不参与比较）。
    pub fn same_keys(&self, other: &Self) -> bool {
        self.key_code == other.key_code && self.modifiers == other.modifiers
    }

    /// 显示串：修饰符按 ⌃⌥⇧⌘ 顺序，后接键名。
    pub fn display(&self) -> String {
        let mut out = String::new();
        for (bit, symbol) in [
            (MOD_CONTROL, '⌃'),
            (MOD_OPTION, '⌥'),
            (MOD_SHIFT, '⇧'),
            (MOD_COMMAND, '⌘'),
        ] {
            if self.modifiers & bit != 0 {
                out.push(symbol);
            }
        }
        out + &self.key_label
    }

    /// 是否合法：键码 < 128、键名非空、无未知修饰位、至少含 Control/Option/Command 之一（仅 Shift 不合法）。
    pub fn is_valid(&self) -> bool {
        let allowed = MOD_CONTROL | MOD_OPTION | MOD_SHIFT | MOD_COMMAND;
        self.key_code < 128
            && !self.key_label.is_empty()
            && self.modifiers & !allowed == 0
            && self.modifiers & (MOD_CONTROL | MOD_OPTION | MOD_COMMAND) != 0
    }

    /// 由一次按键组合出快捷键（录入器用）。
    ///
    /// 输入：macOS 虚拟键码、Carbon 修饰位、该键不带修饰时的字符（外壳从按键事件取）。
    /// 输出：合法时返回快捷键；键名取固定名称表，否则取字符大写；无效组合返回 `None`（外壳发出提示音）。
    pub fn capture(key_code: u32, modifiers: u32, characters: Option<&str>) -> Option<Self> {
        let label = key_name(key_code)
            .map(str::to_string)
            .or_else(|| {
                characters
                    .filter(|c| !c.is_empty())
                    .map(|c| c.to_uppercase())
            })
            .unwrap_or_default();
        let shortcut = Self {
            key_code,
            modifiers,
            key_label: label,
        };
        shortcut.is_valid().then_some(shortcut)
    }

    fn to_json(&self) -> Value {
        json!({"keyCode": self.key_code, "modifiers": self.modifiers, "keyLabel": self.key_label})
    }

    fn from_json(value: &Value) -> Option<Self> {
        let object = value.as_object()?;
        Some(Self {
            key_code: u32_field(object.get("keyCode")?)?,
            modifiers: u32_field(object.get("modifiers")?)?,
            key_label: object.get("keyLabel")?.as_str()?.to_string(),
        })
    }
}

/// 固定键名表（Return、Tab、Space、方向键、F1–F12 等）。
fn key_name(key_code: u32) -> Option<&'static str> {
    Some(match key_code {
        36 => "Return",
        48 => "Tab",
        49 => "Space",
        51 => "⌫",
        53 => "Esc",
        76 => "Enter",
        117 => "⌦",
        123 => "←",
        124 => "→",
        125 => "↓",
        126 => "↑",
        115 => "Home",
        119 => "End",
        116 => "PageUp",
        121 => "PageDown",
        122 => "F1",
        120 => "F2",
        99 => "F3",
        118 => "F4",
        96 => "F5",
        97 => "F6",
        98 => "F7",
        100 => "F8",
        101 => "F9",
        109 => "F10",
        103 => "F11",
        111 => "F12",
        _ => return None,
    })
}

/// JSON 数值读成 u32（对应 Swift `UInt32` 解码：负数、小数、越界都失败）。
fn u32_field(value: &Value) -> Option<u32> {
    let number = value.as_number()?;
    if let Some(v) = number.as_u64() {
        return u32::try_from(v).ok();
    }
    let f = number.as_f64()?;
    (f.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(&f)).then_some(f as u32)
}

/// JSON 数值读成 i64（对应 Swift `Int` 解码）。
fn i64_field(value: &Value) -> Option<i64> {
    let number = value.as_number()?;
    if let Some(v) = number.as_i64() {
        return Some(v);
    }
    let f = number.as_f64()?;
    (f.fract() == 0.0 && f.abs() < 9.0e15).then_some(f as i64)
}

/// 应用设置。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppSettings {
    pub shelf_shortcut: KeyboardShortcut,
    pub latest_shortcut: KeyboardShortcut,
    pub trigger_corner: TriggerCorner,
    pub clipboard_shortcut: KeyboardShortcut,
    pub records_clipboard: bool,
    pub clipboard_retention_days: u32,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            shelf_shortcut: KeyboardShortcut::shelf(),
            latest_shortcut: KeyboardShortcut::latest(),
            trigger_corner: TriggerCorner::TopLeft,
            clipboard_shortcut: KeyboardShortcut::clipboard(),
            records_clipboard: true,
            clipboard_retention_days: 3,
        }
    }
}

impl AppSettings {
    /// 展开/收起与最近文件两个快捷键相同。
    pub fn shortcuts_conflict(&self) -> bool {
        self.shelf_shortcut.same_keys(&self.latest_shortcut)
    }

    /// 剪贴板快捷键与展开/收起或最近文件相同。
    pub fn clipboard_shortcut_conflicts(&self) -> bool {
        self.clipboard_shortcut.same_keys(&self.shelf_shortcut)
            || self.clipboard_shortcut.same_keys(&self.latest_shortcut)
    }

    /// 任意两个功能的快捷键相同。
    pub fn any_shortcut_conflict(&self) -> bool {
        self.shortcuts_conflict() || self.clipboard_shortcut_conflicts()
    }

    /// 序列化为与 Swift 版一致的 JSON 对象（键名同属性名）。
    pub fn to_json(&self) -> String {
        let mut map = Map::new();
        map.insert("shelfShortcut".into(), self.shelf_shortcut.to_json());
        map.insert("latestShortcut".into(), self.latest_shortcut.to_json());
        map.insert("triggerCorner".into(), json!(self.trigger_corner.raw_value()));
        map.insert(
            "clipboardShortcut".into(),
            self.clipboard_shortcut.to_json(),
        );
        map.insert("recordsClipboard".into(), json!(self.records_clipboard));
        map.insert(
            "clipboardRetentionDays".into(),
            json!(self.clipboard_retention_days),
        );
        Value::Object(map).to_string()
    }

    /// 解码（不含加载规则）：前三项必须有；剪贴板三项缺失（或为 null）取默认（旧版迁移）；
    /// 类型不符一律失败。
    fn decode(bytes: &[u8]) -> Option<Self> {
        let root: Value = serde_json::from_slice(bytes).ok()?;
        let object = root.as_object()?;
        let defaults = Self::default();
        let optional = |key: &str| object.get(key).filter(|v| !v.is_null());
        let clipboard_retention_days = match optional("clipboardRetentionDays") {
            Some(v) => i64_field(v)?,
            None => i64::from(defaults.clipboard_retention_days),
        };
        Some(Self {
            shelf_shortcut: KeyboardShortcut::from_json(object.get("shelfShortcut")?)?,
            latest_shortcut: KeyboardShortcut::from_json(object.get("latestShortcut")?)?,
            trigger_corner: TriggerCorner::from_raw_value(
                object.get("triggerCorner")?.as_str()?,
            )?,
            clipboard_shortcut: match optional("clipboardShortcut") {
                Some(v) => KeyboardShortcut::from_json(v)?,
                None => defaults.clipboard_shortcut,
            },
            records_clipboard: match optional("recordsClipboard") {
                Some(v) => v.as_bool()?,
                None => defaults.records_clipboard,
            },
            // 范围外的值（含负数）只保证能表示，由加载规则夹到 1–30。
            clipboard_retention_days: clipboard_retention_days.clamp(0, i64::from(u32::MAX))
                as u32,
        })
    }

    /// 按加载规则解析 settings.json 内容（对应原版 `AppSettings.load`）。
    ///
    /// - 解码失败、展开/最近文件任一无效或二者相同 → 全部默认；
    /// - 剪贴板快捷键无效或与前两者冲突 → 重置为 ⌃⌥V；仍冲突 → ⌃⌥⇧V；
    /// - 保留天数夹到 1–30。
    pub fn from_json(bytes: &[u8]) -> Self {
        let Some(mut value) = Self::decode(bytes) else {
            return Self::default();
        };
        if !value.shelf_shortcut.is_valid()
            || !value.latest_shortcut.is_valid()
            || value.shortcuts_conflict()
        {
            return Self::default();
        }
        if !value.clipboard_shortcut.is_valid() || value.clipboard_shortcut_conflicts() {
            value.clipboard_shortcut = KeyboardShortcut::clipboard();
        }
        if value.clipboard_shortcut_conflicts() {
            value.clipboard_shortcut =
                KeyboardShortcut::make(9, MOD_CONTROL | MOD_OPTION | MOD_SHIFT, "V");
        }
        value.clipboard_retention_days = value.clipboard_retention_days.clamp(1, 30);
        value
    }
}

/// 下拉里的保留天数选项：候选并入当前值，升序去重。
pub fn retention_options(current: u32) -> Vec<u32> {
    let mut options: Vec<u32> = RETENTION_CHOICES.to_vec();
    if !options.contains(&current) {
        options.push(current);
        options.sort_unstable();
    }
    options
}

/// 设置的运行状态：当前值与文件位置。
#[derive(Debug)]
pub struct SettingsState {
    value: AppSettings,
    path: PathBuf,
}

impl SettingsState {
    /// 打开时加载 settings.json。输入：数据根。输出：状态；文件缺失、不可读或损坏都按默认值处理。
    pub(crate) fn open(ctx: &OpenContext<'_>) -> CoreResult<Self> {
        let path = ctx.root.settings_file();
        let value = std::fs::read(&path)
            .map(|bytes| AppSettings::from_json(&bytes))
            .unwrap_or_default();
        Ok(Self { value, path })
    }

    pub(crate) fn value(&self) -> &AppSettings {
        &self.value
    }

    /// 写盘并更新当前值（先写盘，失败则不改当前值）。
    pub(crate) fn save(&mut self, value: AppSettings) -> CoreResult<()> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| CoreError::io(format!("无法创建目录 {}", parent.display()), e))?;
        }
        atomic_write(&self.path, value.to_json().as_bytes())?;
        self.value = value;
        Ok(())
    }
}
