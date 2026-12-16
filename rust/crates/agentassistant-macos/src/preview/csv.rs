//! CSV 只读表格预览：纯 Rust 解析与资源限制，加上原生 NSScrollView + NSTableView。
//!
//! 行为与 `Sources/Models.swift` 的 `CSVCodec.parse` 保持一致：第一行也是数据，列头为 A、B…AA；
//! 支持带引号字段里的逗号、换行与 `""` 转义，支持 CRLF / LF / CR 换行，保留空字段与不齐行，
//! 拒绝未闭合引号和非法引号，末尾换行不产生假行。额外增加了极端输入的资源上限。

use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSColor, NSControlTextEditingDelegate, NSFont, NSFontWeightRegular, NSLineBreakMode,
    NSScrollView, NSTableColumn, NSTableHeaderView, NSTableView,
    NSTableViewColumnAutoresizingStyle, NSTableViewDataSource, NSTableViewDelegate,
    NSTableViewGridLineStyle, NSTableViewStyle, NSTextField, NSView,
};
use objc2_foundation::{NSInteger, NSPoint, NSRect, NSSize, NSString};

/// 输入文本上限（字节）：避免在预览解析上耗尽内存。
const MAX_INPUT_BYTES: usize = 4 * 1024 * 1024;
/// 最大行数。
const MAX_ROWS: usize = 100_000;
/// 最大列数。
const MAX_COLUMNS: usize = 4096;
/// 单个单元格最大长度（字节）。
const MAX_CELL_BYTES: usize = 256 * 1024;
/// 单元格总数上限。
const MAX_CELLS: usize = 1_000_000;
/// 行高（点）。
const ROW_HEIGHT: f64 = 29.0;
/// 默认列宽（点）。
const COLUMN_WIDTH: f64 = 170.0;
/// 最小列宽（点）。
const MIN_COLUMN_WIDTH: f64 = 70.0;

/// 解析 CSV。输入：完整文本；输出：二维行列表（第一行也是数据，不是表头）。
fn parse_csv(text: &str) -> Result<Vec<Vec<String>>, String> {
    if text.len() > MAX_INPUT_BYTES {
        return Err("CSV 文件过大（超过 4 MiB 上限），请切换到源码视图查看。".into());
    }

    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut closed = false;
    let mut last_was_break = false;
    let mut cell_count = 0usize;

    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    push_char(&mut field, '"')?;
                } else {
                    quoted = false;
                    closed = true;
                }
            } else {
                push_char(&mut field, c)?;
            }
            last_was_break = false;
        } else if c == ',' {
            push_cell(&mut row, &mut field, &mut cell_count)?;
            closed = false;
            last_was_break = false;
        } else if c == '\n' || c == '\r' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            push_cell(&mut row, &mut field, &mut cell_count)?;
            if rows.len() >= MAX_ROWS {
                return Err("CSV 行数过多（超过 100000 行上限），请切换到源码视图查看。".into());
            }
            rows.push(std::mem::take(&mut row));
            closed = false;
            last_was_break = true;
        } else if c == '"' && field.is_empty() && !closed {
            quoted = true;
            last_was_break = false;
        } else {
            if closed || c == '"' {
                return Err("CSV 引号格式不正确，请在源码视图修正。".into());
            }
            push_char(&mut field, c)?;
            last_was_break = false;
        }
    }

    if quoted {
        return Err("CSV 包含未闭合的引号。".into());
    }
    if !last_was_break {
        push_cell(&mut row, &mut field, &mut cell_count)?;
        if rows.len() >= MAX_ROWS {
            return Err("CSV 行数过多（超过 100000 行上限），请切换到源码视图查看。".into());
        }
        rows.push(row);
    }
    if rows.is_empty() {
        rows.push(vec![String::new()]);
    }
    Ok(rows)
}

/// 向当前字段追加一个字符，并检查单元格长度上限。
fn push_char(field: &mut String, c: char) -> Result<(), String> {
    if field.len() + c.len_utf8() > MAX_CELL_BYTES {
        return Err("CSV 单元格内容过长（超过 256 KiB 上限），请切换到源码视图查看。".into());
    }
    field.push(c);
    Ok(())
}

/// 把当前字段收进当前行，并检查列数与单元格总数上限。
fn push_cell(
    row: &mut Vec<String>,
    field: &mut String,
    cell_count: &mut usize,
) -> Result<(), String> {
    if row.len() >= MAX_COLUMNS {
        return Err("CSV 列数过多（超过 4096 列上限），请切换到源码视图查看。".into());
    }
    if *cell_count >= MAX_CELLS {
        return Err("CSV 单元格总数过多（超过 1000000 个上限），请切换到源码视图查看。".into());
    }
    *cell_count += 1;
    row.push(std::mem::take(field));
    Ok(())
}

/// 列序号转 A、B…Z、AA、AB… 的列名（从 0 开始）。
fn column_label(index: usize) -> String {
    let mut n = index.saturating_add(1);
    let mut buf = Vec::new();
    while n > 0 {
        n -= 1;
        buf.push(b'A' + (n % 26) as u8);
        n /= 26;
    }
    buf.reverse();
    String::from_utf8(buf).unwrap_or_default()
}

struct CsvSourceIvars {
    rows: Vec<Vec<String>>,
}

define_class!(
    /// CSV 只读表格的数据源与委托：按单元格提供不可编辑的 NSTextField 标签。
    #[unsafe(super(objc2_foundation::NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "AgentAssistantRSCsvTableSource"]
    #[ivars = CsvSourceIvars]
    struct CsvTableSource;

    unsafe impl NSObjectProtocol for CsvTableSource {}

    unsafe impl NSControlTextEditingDelegate for CsvTableSource {}

    unsafe impl NSTableViewDataSource for CsvTableSource {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn number_of_rows(&self, _table_view: &NSTableView) -> NSInteger {
            self.ivars().rows.len() as NSInteger
        }
    }

    unsafe impl NSTableViewDelegate for CsvTableSource {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn view_for_row(
            &self,
            _table_view: &NSTableView,
            table_column: Option<&NSTableColumn>,
            row: NSInteger,
        ) -> Option<Retained<NSView>> {
            (|| {
                if row < 0 {
                    return None;
                }
                let column = table_column?;
                let column_index: usize = column.identifier().to_string().parse().ok()?;
                let text = self
                    .ivars()
                    .rows
                    .get(row as usize)
                    .and_then(|r| r.get(column_index))
                    .map(String::as_str)
                    .unwrap_or("");
                let mtm = MainThreadMarker::new()?;
                let label = NSTextField::labelWithString(&NSString::from_str(text), mtm);
                // 只读：显式关闭编辑，仅允许选中文本复制。
                label.setEditable(false);
                label.setSelectable(true);
                label.setBordered(false);
                label.setBezeled(false);
                label.setDrawsBackground(false);
                label.setAlignment(objc2_app_kit::NSTextAlignment::Left);
                label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
                label.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(
                    13.0,
                    unsafe { NSFontWeightRegular },
                )));
                label.setTextColor(Some(&NSColor::labelColor()));
                label.setToolTip(Some(&NSString::from_str(text)));
                let view: Retained<NSView> = label.into_super().into_super();
                Some(view)
            })()
        }

        #[unsafe(method(tableView:shouldEditTableColumn:row:))]
        fn should_edit(
            &self,
            _table_view: &NSTableView,
            _column: Option<&NSTableColumn>,
            _row: NSInteger,
        ) -> bool {
            false
        }
    }
);

/// 构建 CSV 只读预览。输入：主线程标记与完整 CSV 文本；输出：根视图为 NSScrollView 的预览，
/// 文档视图为 NSTableView；解析或资源限制失败时返回中文错误。
pub fn build(mtm: MainThreadMarker, source: &str) -> Result<super::Preview, String> {
    let rows = parse_csv(source)?;
    let columns = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);

    let scroll = NSScrollView::initWithFrame(mtm.alloc::<NSScrollView>(), NSRect::ZERO);
    scroll.setHasVerticalScroller(true);
    scroll.setHasHorizontalScroller(true);
    scroll.setAutohidesScrollers(true);

    let table = NSTableView::new(mtm);
    table.setStyle(NSTableViewStyle::Plain);
    table.setRowHeight(ROW_HEIGHT);
    table.setUsesAlternatingRowBackgroundColors(true);
    table.setGridStyleMask(
        NSTableViewGridLineStyle::SolidHorizontalGridLineMask
            | NSTableViewGridLineStyle::SolidVerticalGridLineMask,
    );
    table.setAllowsMultipleSelection(true);
    table.setAllowsColumnReordering(false);
    table.setColumnAutoresizingStyle(NSTableViewColumnAutoresizingStyle::NoColumnAutoresizing);
    if table.headerView().is_none() {
        table.setHeaderView(Some(&NSTableHeaderView::new(mtm)));
    }

    for index in 0..columns {
        let identifier = NSString::from_str(&index.to_string());
        let column = NSTableColumn::initWithIdentifier(mtm.alloc::<NSTableColumn>(), &identifier);
        column.setTitle(&NSString::from_str(&column_label(index)));
        column.setEditable(false);
        column.setWidth(COLUMN_WIDTH);
        column.setMinWidth(MIN_COLUMN_WIDTH);
        table.addTableColumn(&column);
    }

    let this = mtm
        .alloc::<CsvTableSource>()
        .set_ivars(CsvSourceIvars { rows });
    let source_obj: Retained<CsvTableSource> = unsafe { msg_send![super(this), init] };
    unsafe {
        table.setDataSource(Some(ProtocolObject::from_ref(&*source_obj)));
        table.setDelegate(Some(ProtocolObject::from_ref(&*source_obj)));
    }

    let width = columns as f64 * COLUMN_WIDTH;
    let height = (source_obj.ivars().rows.len().max(1)) as f64 * ROW_HEIGHT;
    table.setFrame(NSRect::new(NSPoint::ZERO, NSSize::new(width, height)));
    table.reloadData();

    scroll.setDocumentView(Some(&table));
    let view: Retained<NSView> = scroll.into_super();
    Ok(super::Preview {
        view,
        _owner: Box::new(source_obj),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(text: &str) -> Vec<Vec<String>> {
        parse_csv(text).expect("应能解析")
    }

    #[test]
    fn empty_input_has_single_empty_cell() {
        assert_eq!(parsed(""), vec![vec![""]]);
    }

    #[test]
    fn first_row_is_data_and_empty_fields_are_kept() {
        assert_eq!(
            parsed("name,age\n,18\n,,"),
            vec![vec!["name", "age"], vec!["", "18"], vec!["", "", ""]]
        );
    }

    #[test]
    fn trailing_commas_keep_trailing_empty_columns() {
        assert_eq!(parsed("a,"), vec![vec!["a", ""]]);
        assert_eq!(parsed("a,,b,"), vec![vec!["a", "", "b", ""]]);
        assert_eq!(parsed(",a"), vec![vec!["", "a"]]);
    }

    #[test]
    fn ragged_rows_are_preserved() {
        assert_eq!(
            parsed("a,b,c\nx\ny,z"),
            vec![vec!["a", "b", "c"], vec!["x"], vec!["y", "z"]]
        );
    }

    #[test]
    fn handles_lf_crlf_and_cr_record_breaks() {
        assert_eq!(parsed("a,b\nc,d"), vec![vec!["a", "b"], vec!["c", "d"]]);
        assert_eq!(
            parsed("a,b\r\nc,d\r\n"),
            vec![vec!["a", "b"], vec!["c", "d"]]
        );
        assert_eq!(parsed("a,b\rc,d\r"), vec![vec!["a", "b"], vec!["c", "d"]]);
    }

    #[test]
    fn final_line_break_does_not_create_phantom_row() {
        assert_eq!(parsed("a,b\n"), vec![vec!["a", "b"]]);
        assert_eq!(parsed("a,b\r\n"), vec![vec!["a", "b"]]);
        assert_eq!(parsed("\n"), vec![vec![""]]);
    }

    #[test]
    fn blank_line_between_records_is_a_row() {
        assert_eq!(parsed("a\n\nb\n"), vec![vec!["a"], vec![""], vec!["b"]]);
    }

    #[test]
    fn quoted_fields_handle_commas_newlines_and_crlf() {
        assert_eq!(
            parsed("\"a,b\",\"line1\nline2\",\"crlf\r\nend\""),
            vec![vec!["a,b", "line1\nline2", "crlf\r\nend"]]
        );
        // 引号内换行后接逗号与后续行，不应破坏记录边界。
        assert_eq!(
            parsed("\"x\ny\",z\n1,2"),
            vec![vec!["x\ny", "z"], vec!["1", "2"]]
        );
    }

    #[test]
    fn escaped_double_quotes() {
        assert_eq!(
            parsed("\"he said \"\"hi\"\"\",\"\"\"\",\"a\"\"b\""),
            vec![vec!["he said \"hi\"", "\"", "a\"b"]]
        );
    }

    #[test]
    fn unicode_and_emoji_are_preserved() {
        assert_eq!(
            parsed("中文,🙂\n\"多行\n中文\",尾"),
            vec![vec!["中文", "🙂"], vec!["多行\n中文", "尾"]]
        );
    }

    #[test]
    fn rejects_unclosed_quote() {
        for input in ["\"unclosed", "a,\"unclosed\nstill", "\"a\"\"", "\"line\r\n"] {
            let err = parse_csv(input).expect_err("未闭合引号必须报错");
            assert!(err.contains("未闭合"), "错误信息应说明未闭合引号：{err}");
        }
    }

    #[test]
    fn rejects_invalid_quotes() {
        for input in ["a\"b", "\"a\"b", "\"a\" \"b\""] {
            let err = parse_csv(input).expect_err("非法引号必须报错");
            assert!(err.contains("引号格式"), "错误信息应说明引号格式：{err}");
        }
    }

    #[test]
    fn column_labels_follow_bijunctive_base26() {
        assert_eq!(column_label(0), "A");
        assert_eq!(column_label(1), "B");
        assert_eq!(column_label(25), "Z");
        assert_eq!(column_label(26), "AA");
        assert_eq!(column_label(27), "AB");
        assert_eq!(column_label(51), "AZ");
        assert_eq!(column_label(52), "BA");
        assert_eq!(column_label(701), "ZZ");
        assert_eq!(column_label(702), "AAA");
    }

    #[test]
    fn resource_limits_reject_extreme_inputs() {
        let too_large = "a".repeat(MAX_INPUT_BYTES + 1);
        assert!(parse_csv(&too_large).unwrap_err().contains("文件过大"));

        let too_many_columns = vec![""; MAX_COLUMNS + 1].join(",");
        assert!(parse_csv(&too_many_columns)
            .unwrap_err()
            .contains("列数过多"));

        let too_many_rows = "a\n".repeat(MAX_ROWS + 1);
        assert!(parse_csv(&too_many_rows).unwrap_err().contains("行数过多"));

        let long_cell = "a".repeat(MAX_CELL_BYTES + 1);
        assert!(parse_csv(&long_cell)
            .unwrap_err()
            .contains("单元格内容过长"));
    }
}
