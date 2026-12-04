//! 新建文档规则（任务单 03）：名称规整、扩展名不重复追加、五种初始内容。纯函数，无状态。
//! 行为来源：原版 `App.swift:167-176`。

/// “新建”子菜单的文档类型（扩展名），顺序即菜单顺序。
pub const NEW_DOCUMENT_EXTENSIONS: [&str; 5] = ["md", "txt", "json", "xml", "csv"];
/// 名称输入框的默认值。
pub const DEFAULT_NEW_DOCUMENT_NAME: &str = "未命名";

/// 新建子菜单项标题。输入：扩展名。输出：如 `MD 文档`。
pub fn new_document_menu_title(ext: &str) -> String {
    format!("{} 文档", ext.to_uppercase())
}

/// 名称输入对话框标题。输入：扩展名。输出：如 `新建 MD 文档`。
pub fn new_document_dialog_title(ext: &str) -> String {
    format!("新建 {} 文档", ext.to_uppercase())
}

/// 新建文档的文件名。输入：用户输入的名称、扩展名（不含点）。
/// 规则：去掉首尾空白；为空则 `未命名.<ext>`；已以 `.<ext>`（不区分大小写）结尾则不重复追加。
pub fn new_document_file_name(input: &str, ext: &str) -> String {
    let base = input.trim();
    if base.is_empty() {
        return format!("{DEFAULT_NEW_DOCUMENT_NAME}.{ext}");
    }
    if base.to_lowercase().ends_with(&format!(".{ext}")) {
        base.to_string()
    } else {
        format!("{base}.{ext}")
    }
}

/// 新建文档的初始内容。输入：扩展名。输出：UTF-8 文本；txt 与未知类型为空。
pub fn new_document_initial_content(ext: &str) -> &'static str {
    match ext {
        "json" => "{\n  \"note\": \"\"\n}\n",
        "xml" => "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<note>\n  <text></text>\n</note>\n",
        "csv" => "名称,内容\n便签,\n",
        "md" => "# 便签\n\n",
        _ => "",
    }
}

/// 本地时间戳 `yyyyMMdd-HHmmss`。输入：自 Unix 纪元起的秒数（可为负）、本地时区偏移秒数。
pub fn local_stamp(unix_secs: i64, utc_offset_secs: i64) -> String {
    let local = unix_secs + utc_offset_secs;
    let days = local.div_euclid(86_400);
    let rem = local.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}{m:02}{d:02}-{:02}{:02}{:02}",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// 自 1970-01-01 起的天数转公历年月日（Howard Hinnant 的 civil_from_days 算法）。
pub(crate) fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}
