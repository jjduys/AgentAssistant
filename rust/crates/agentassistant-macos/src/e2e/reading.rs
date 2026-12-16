//! 通过编辑窗口和实际按钮验证只读视图，不直接调用解析器。
use super::{ensure, E2e, E2eResult};
use crate::editor;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSFont, NSFontAttributeName, NSOutlineView, NSTableView, NSTextField, NSTextView, NSView,
};
use objc2_foundation::{NSSize, NSString};

fn open(e: &E2e, name: &str, source: &str) -> E2eResult {
    e.seed_file(name, source)?;
    e.app(|app| editor::open_file(app, name));
    ensure!(
        e.wait_until(2., |app| app.editors.has_window(name)),
        "未打开 {name}"
    );
    e.spin(0.15);
    Ok(())
}
fn switch(e: &E2e, name: &str) -> E2eResult {
    let button = e
        .app(|app| app.editors.reader_button(name))
        .ok_or("缺少切换按钮")?;
    ensure!(
        button.window().is_some() && !button.isHidden(),
        "模式按钮未显示"
    );
    // SAFETY: 目标是仍由当前窗口拥有的代理，在 App 借用之外派发。
    unsafe { button.performClick(None) };
    e.spin(0.1);
    Ok(())
}
fn doc(e: &E2e, name: &str) -> Result<Retained<NSView>, String> {
    let view = e
        .app(|app| app.editors.reader_document(name))
        .ok_or_else(|| format!("{name} 未显示阅读视图"))?;
    ensure!(
        view.frame().size.width > 50. && view.frame().size.height > 0.,
        "{name} 内容尺寸无效 {:?}",
        view.frame()
    );
    Ok(view)
}
fn cell(table: &NSTableView, col: isize, row: isize) -> Result<String, String> {
    let label = table
        .viewAtColumn_row_makeIfNecessary(col, row, true)
        .and_then(|v| v.downcast::<NSTextField>().ok())
        .ok_or_else(|| format!("缺少单元格 {row},{col}"))?;
    ensure!(!label.isEditable(), "单元格应只读");
    Ok(label.stringValue().to_string())
}
fn close(e: &E2e, name: &str) -> E2eResult {
    if let Some(w) = e.app(|app| app.editors.window(name)) {
        w.performClose(None);
        ensure!(
            e.wait_until(2., |app| !app.editors.has_window(name)),
            "关闭失败 {name}"
        );
    }
    Ok(())
}
fn disk(e: &E2e, name: &str) -> Result<String, String> {
    std::fs::read_to_string(e.root().files_dir().join(name)).map_err(|x| x.to_string())
}
pub fn run(e: &mut E2e) -> E2eResult {
    e.clear_files()?;
    let result = scenarios(e);
    for name in [
        "说明.md",
        "数据.csv",
        "树.json",
        "坏.json",
        "坏.csv",
        "普通.txt",
        "新.markdown",
    ] {
        close(e, name)?;
    }
    e.clear_files()?;
    super::open_edit::settle_inactive(e);
    result
}
fn scenarios(e: &E2e) -> E2eResult {
    let md = "说明.md";
    let original = "# 中文😀\n- **重要**\n1. 顺序\n~~~\n";
    open(e, md, original)?;
    ensure!(doc(e, md).is_err(), "Markdown 应默认编辑");
    switch(e, md)?;
    let v = doc(e, md)?
        .downcast::<NSTextView>()
        .map_err(|_| "非原生 Markdown 文本")?;
    ensure!(
        !v.isEditable()
            && v.isSelectable()
            && v.string()
                .to_string()
                .starts_with("中文😀\n• 重要\n1. 顺序"),
        "Markdown 样式或文字错误"
    );
    // SAFETY: 上面已确认存在首个字符，读取标题字体。
    let font = unsafe {
        v.textStorage().and_then(|s| {
            s.attribute_atIndex_effectiveRange(NSFontAttributeName, 0, std::ptr::null_mut())
        })
    }
    .and_then(|f| f.downcast::<NSFont>().ok())
    .ok_or("标题没有字体")?;
    ensure!(
        font.pointSize().is_finite() && font.pointSize() > 15.,
        "标题字号未放大"
    );
    let w = e.app(|app| app.editors.window(md)).ok_or("窗口不存在")?;
    w.setContentSize(NSSize::new(720., 500.));
    e.spin(0.15);
    ensure!(
        doc(e, md)?
            .enclosingScrollView()
            .is_some_and(|s| s.frame().size.width <= 721.),
        "缩放未同步"
    );
    switch(e, md)?;
    ensure!(disk(e, md)? == original, "阅读改写了 Markdown");
    let view = e.app(|app| app.editors.text_view(md)).ok_or("无源码")?;
    view.setString(&NSString::from_str("## 新标题"));
    view.didChangeText();
    switch(e, md)?;
    ensure!(
        doc(e, md)?
            .downcast_ref::<NSTextView>()
            .is_some_and(|t| t.string().to_string() == "新标题"),
        "未读取编辑缓冲"
    );
    ensure!(
        e.wait_until(2., |app| app.editors.is_dirty(md) == Some(false))
            && disk(e, md)? == "## 新标题",
        "保存应保留源码标记"
    );
    e.seed_file(md, "# 外部更新")?;
    ensure!(
        e.wait_until(2., |app| app.editors.reader_document(md).is_some_and(|v| v
            .downcast_ref::<NSTextView>()
            .is_some_and(|t| t.string().to_string() == "外部更新"))),
        "外部更新未热重载"
    );
    let csv = "数据.csv";
    let data = "姓名,城市,备注\r\n小王,\"上海,中国\",\"甲\n乙\"\r\n小李,,\r\n";
    open(e, csv, data)?;
    let table = doc(e, csv)?
        .downcast::<NSTableView>()
        .map_err(|_| "CSV 未显示表格")?;
    ensure!(
        table.numberOfRows() == 3
            && table.numberOfColumns() == 3
            && table.tableColumns().objectAtIndex(0).title().to_string() == "A",
        "CSV 表头或维度错误"
    );
    ensure!(
        cell(&table, 0, 0)? == "姓名"
            && cell(&table, 1, 1)? == "上海,中国"
            && cell(&table, 2, 1)? == "甲\n乙"
            && cell(&table, 2, 2)?.is_empty(),
        "CSV 内容不符"
    );
    switch(e, csv)?;
    ensure!(doc(e, csv).is_err() && doc(e, md).is_ok(), "多标签模式串扰");
    switch(e, csv)?;
    close(e, csv)?;
    ensure!(disk(e, csv)? == data, "CSV 被改写");
    let json = "树.json";
    let raw = r#"{"清单":[true,123456789012345678901234567890,null]}"#;
    open(e, json, raw)?;
    let tree = doc(e, json)?
        .downcast::<NSOutlineView>()
        .map_err(|_| "JSON 未显示树")?;
    ensure!(
        tree.numberOfRows() == 5
            && cell(&tree, 0, 1)? == "清单"
            && cell(&tree, 0, 2)? == "[0]"
            && cell(&tree, 2, 3)? == "123456789012345678901234567890",
        "JSON 展开内容错误，行数 {}",
        tree.numberOfRows()
    );
    let item = tree.itemAtRow(1).ok_or("缺少数组节点")?;
    // SAFETY: 节点来自这棵树且窗口仍持有其数据源。
    unsafe {
        tree.collapseItem(Some(&item));
    }
    ensure!(tree.numberOfRows() == 2, "树未收起");
    unsafe {
        tree.expandItem(Some(&item));
    }
    ensure!(tree.numberOfRows() == 5, "树未展开");
    switch(e, json)?;
    close(e, json)?;
    ensure!(disk(e, json)? == raw, "JSON 被改写");
    open(e, json, raw)?;
    ensure!(doc(e, json).is_ok(), "重开未恢复默认阅读");
    for (name, bad) in [("坏.json", "{"), ("坏.csv", "\"无结尾")] {
        open(e, name, bad)?;
        ensure!(
            doc(e, name).is_err()
                && e.app(|a| a.editors.status_of(name))
                    .is_some_and(|s| s.contains("已保留源码"))
                && disk(e, name)? == bad,
            "{name} 未安全回退"
        );
    }
    open(e, "普通.txt", "原样")?;
    ensure!(
        e.app(|a| a.editors.reader_button("普通.txt")).is_none(),
        "普通文本不该有按钮"
    );
    open(e, "新.markdown", "**说明**")?;
    switch(e, "新.markdown")?;
    doc(e, "新.markdown")?;
    Ok(())
}
