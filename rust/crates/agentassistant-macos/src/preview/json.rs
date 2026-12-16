use std::cmp::min;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSColor, NSControlTextEditingDelegate, NSFont, NSFontWeightMedium, NSFontWeightRegular,
    NSLineBreakMode, NSOutlineView, NSOutlineViewDataSource, NSOutlineViewDelegate, NSScrollView,
    NSTableColumn, NSTextField, NSView,
};
use objc2_foundation::{NSRect, NSString};
use serde_json::Value;

/// 最大允许的 JSON 输入字节数（8 MiB）。
const MAX_INPUT_BYTES: usize = 8 * 1024 * 1024;
/// 最大允许的 JSON 嵌套深度（根节点为 0 层）。
const MAX_DEPTH: usize = 64;
/// 最大允许的树节点总数，防止极端输入耗尽内存或阻塞界面。
const MAX_NODES: usize = 100_000;
/// 单元格内展示文本的最大字符数，避免超长单行文本拖慢 AppKit 排版。
const MAX_CELL_DISPLAY_CHARS: usize = 2_000;
/// 节点数不超过该阈值时默认全量展开，否则仅展开根节点。
const MAX_AUTO_EXPAND_NODES: usize = 2_000;

/// JSON 节点的值类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsonKind {
    Object,
    Array,
    String,
    Number,
    Boolean,
    Null,
}

impl JsonKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Object => "object",
            Self::Array => "array",
            Self::String => "string",
            Self::Number => "number",
            Self::Boolean => "boolean",
            Self::Null => "null",
        }
    }

    pub fn is_container(self) -> bool {
        matches!(self, Self::Object | Self::Array)
    }
}

/// 扁平化存储的单个 JSON 树节点。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonNodeData {
    pub key: String,
    pub kind: JsonKind,
    pub value: String,
    pub children: Vec<usize>,
}

/// 迭代构建、无递归析构的 JSON 只读树模型。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonTree {
    nodes: Vec<JsonNodeData>,
}

impl JsonTree {
    /// 解析 JSON 文本为只读树；空输入、非法语法、过深或超限输入均返回中文错误。
    pub fn parse(source: &str) -> Result<Self, String> {
        if source.trim().is_empty() {
            return Err("JSON 内容为空，无法解析为树形视图。".to_string());
        }
        if source.len() > MAX_INPUT_BYTES {
            return Err(format!(
                "JSON 内容过大（{} 字节，超过 {} 字节上限）。",
                source.len(),
                MAX_INPUT_BYTES
            ));
        }

        let root_val: Value = serde_json::from_str(source).map_err(format_parse_error)?;
        Self::from_value(&root_val)
    }

    fn from_value(root_val: &Value) -> Result<Self, String> {
        let mut nodes = Vec::new();
        let root_node = make_node_data("根节点".to_string(), root_val);
        nodes.push(root_node);

        // 使用显式栈进行迭代展开，避免深层 JSON 触发调用栈溢出。
        let mut stack: Vec<(usize, &Value, usize)> = vec![(0, root_val, 0)];

        while let Some((parent_idx, val, depth)) = stack.pop() {
            match val {
                Value::Object(map) => {
                    if !map.is_empty() && depth + 1 > MAX_DEPTH {
                        return Err(format!("JSON 嵌套层数过深（超过 {} 层上限）。", MAX_DEPTH));
                    }
                    let mut child_indices = Vec::with_capacity(map.len());
                    for (k, child_val) in map.iter() {
                        if nodes.len() >= MAX_NODES {
                            return Err(format!(
                                "JSON 节点数量过多（超过 {} 个上限）。",
                                MAX_NODES
                            ));
                        }
                        let child_idx = nodes.len();
                        nodes.push(make_node_data(k.clone(), child_val));
                        child_indices.push((child_idx, child_val));
                    }
                    nodes[parent_idx].children =
                        child_indices.iter().map(|(idx, _)| *idx).collect();
                    for (child_idx, child_val) in child_indices.into_iter().rev() {
                        if matches!(child_val, Value::Object(_) | Value::Array(_)) {
                            stack.push((child_idx, child_val, depth + 1));
                        }
                    }
                }
                Value::Array(arr) => {
                    if !arr.is_empty() && depth + 1 > MAX_DEPTH {
                        return Err(format!("JSON 嵌套层数过深（超过 {} 层上限）。", MAX_DEPTH));
                    }
                    let mut child_indices = Vec::with_capacity(arr.len());
                    for (i, child_val) in arr.iter().enumerate() {
                        if nodes.len() >= MAX_NODES {
                            return Err(format!(
                                "JSON 节点数量过多（超过 {} 个上限）。",
                                MAX_NODES
                            ));
                        }
                        let child_idx = nodes.len();
                        nodes.push(make_node_data(format!("[{i}]"), child_val));
                        child_indices.push((child_idx, child_val));
                    }
                    nodes[parent_idx].children =
                        child_indices.iter().map(|(idx, _)| *idx).collect();
                    for (child_idx, child_val) in child_indices.into_iter().rev() {
                        if matches!(child_val, Value::Object(_) | Value::Array(_)) {
                            stack.push((child_idx, child_val, depth + 1));
                        }
                    }
                }
                _ => {}
            }
        }

        Ok(Self { nodes })
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    #[cfg(test)]
    pub fn root(&self) -> &JsonNodeData {
        &self.nodes[0]
    }

    pub fn node(&self, index: usize) -> Option<&JsonNodeData> {
        self.nodes.get(index)
    }
}

fn make_node_data(key: String, val: &Value) -> JsonNodeData {
    match val {
        Value::Object(map) => JsonNodeData {
            key,
            kind: JsonKind::Object,
            value: format!("{} 项", map.len()),
            children: Vec::new(),
        },
        Value::Array(arr) => JsonNodeData {
            key,
            kind: JsonKind::Array,
            value: format!("{} 项", arr.len()),
            children: Vec::new(),
        },
        Value::String(s) => JsonNodeData {
            key,
            kind: JsonKind::String,
            value: s.clone(),
            children: Vec::new(),
        },
        Value::Number(n) => JsonNodeData {
            key,
            kind: JsonKind::Number,
            value: n.to_string(),
            children: Vec::new(),
        },
        Value::Bool(b) => JsonNodeData {
            key,
            kind: JsonKind::Boolean,
            value: if *b { "true" } else { "false" }.to_string(),
            children: Vec::new(),
        },
        Value::Null => JsonNodeData {
            key,
            kind: JsonKind::Null,
            value: "null".to_string(),
            children: Vec::new(),
        },
    }
}

fn format_parse_error(err: serde_json::Error) -> String {
    let msg = err.to_string();
    if msg.contains("recursion limit") {
        return format!(
            "JSON 嵌套层数过深（第 {} 行第 {} 列），超过解析上限。",
            err.line(),
            err.column()
        );
    }
    let category = match err.classify() {
        serde_json::error::Category::Eof => "内容不完整或意外结束",
        serde_json::error::Category::Syntax => "语法格式错误",
        serde_json::error::Category::Data => "数据值无效",
        serde_json::error::Category::Io => "读取输入失败",
    };
    format!(
        "JSON 解析失败（{}，第 {} 行第 {} 列）。",
        category,
        err.line(),
        err.column()
    )
}

fn truncate_for_display(text: &str) -> String {
    let mut chars = text.chars();
    let prefix: String = chars.by_ref().take(MAX_CELL_DISPLAY_CHARS).collect();
    if chars.next().is_some() {
        format!("{prefix}…")
    } else {
        prefix
    }
}

/// `NSOutlineView` 使用的节点标识对象，仅保存树节点下标以避免循环引用。
struct OutlineItemIvars {
    node_id: usize,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "AgentAssistantRSJsonOutlineItem"]
    #[ivars = OutlineItemIvars]
    struct JsonOutlineItem;

    unsafe impl NSObjectProtocol for JsonOutlineItem {}
);

impl JsonOutlineItem {
    fn new(mtm: MainThreadMarker, node_id: usize) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(OutlineItemIvars { node_id });
        unsafe { objc2::msg_send![super(this), init] }
    }
}

struct OutlineCoordinatorIvars {
    tree: JsonTree,
    items: Vec<Retained<JsonOutlineItem>>,
}

define_class!(
    /// `NSOutlineView` 的只读数据源与代理，由 `Preview._owner` 强持有。
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "AgentAssistantRSJsonOutlineCoordinator"]
    #[ivars = OutlineCoordinatorIvars]
    struct JsonOutlineCoordinator;

    unsafe impl NSObjectProtocol for JsonOutlineCoordinator {}

    unsafe impl NSControlTextEditingDelegate for JsonOutlineCoordinator {}

    unsafe impl NSOutlineViewDataSource for JsonOutlineCoordinator {
        #[unsafe(method(outlineView:numberOfChildrenOfItem:))]
        fn number_of_children(
            &self,
            _outline_view: &NSOutlineView,
            item: Option<&AnyObject>,
        ) -> isize {
            match item {
                None => 1,
                Some(obj) => obj
                    .downcast_ref::<JsonOutlineItem>()
                    .and_then(|node_item| self.ivars().tree.node(node_item.ivars().node_id))
                    .map_or(0, |n| n.children.len() as isize),
            }
        }

        #[unsafe(method_id(outlineView:child:ofItem:))]
        fn child_of_item(
            &self,
            _outline_view: &NSOutlineView,
            index: isize,
            item: Option<&AnyObject>,
        ) -> Retained<AnyObject> {
            let ivars = self.ivars();
            let target_id = match item {
                None => 0,
                Some(obj) => {
                    let parent_id = obj
                        .downcast_ref::<JsonOutlineItem>()
                        .map_or(0, |i| i.ivars().node_id);
                    ivars
                        .tree
                        .node(parent_id)
                        .and_then(|n| {
                            usize::try_from(index)
                                .ok()
                                .and_then(|i| n.children.get(i).copied())
                        })
                        .unwrap_or(0)
                }
            };
            let target_id = min(target_id, ivars.items.len().saturating_sub(1));
            Retained::into_super(Retained::into_super(ivars.items[target_id].clone()))
        }

        #[unsafe(method(outlineView:isItemExpandable:))]
        fn is_item_expandable(&self, _outline_view: &NSOutlineView, item: &AnyObject) -> bool {
            item.downcast_ref::<JsonOutlineItem>()
                .and_then(|node_item| self.ivars().tree.node(node_item.ivars().node_id))
                .is_some_and(|n| !n.children.is_empty())
        }
    }

    unsafe impl NSOutlineViewDelegate for JsonOutlineCoordinator {
        #[unsafe(method_id(outlineView:viewForTableColumn:item:))]
        fn view_for_table_column(
            &self,
            outline_view: &NSOutlineView,
            table_column: Option<&NSTableColumn>,
            item: &AnyObject,
        ) -> Option<Retained<NSView>> {
            (|| {
                let col_id = table_column?.identifier().to_string();
                let node_item = item.downcast_ref::<JsonOutlineItem>()?;
                let node = self.ivars().tree.node(node_item.ivars().node_id)?;
                let mtm = MainThreadMarker::from(outline_view);

                let (text, is_type_col) = match col_id.as_str() {
                    "key" => (truncate_for_display(&node.key), false),
                    "type" => (node.kind.as_str().to_string(), true),
                    "value" => (truncate_for_display(&node.value), false),
                    _ => return None,
                };

                let field = NSTextField::labelWithString(&NSString::from_str(&text), mtm);
                field.setEditable(false);
                field.setSelectable(true);
                field.setBordered(false);
                field.setDrawsBackground(false);
                field.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);

                if is_type_col {
                    field.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(
                        12.0,
                        unsafe { NSFontWeightMedium },
                    )));
                    field.setTextColor(Some(&NSColor::secondaryLabelColor()));
                } else {
                    field.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(
                        13.0,
                        unsafe { NSFontWeightRegular },
                    )));
                    if col_id == "value"
                        && (node.kind.is_container() || node.kind == JsonKind::Null)
                    {
                        field.setTextColor(Some(&NSColor::secondaryLabelColor()));
                    } else {
                        field.setTextColor(Some(&NSColor::labelColor()));
                    }
                }

                Some(Retained::into_super(Retained::into_super(field)))
            })()
        }

        #[unsafe(method(outlineView:shouldEditTableColumn:item:))]
        fn should_edit_table_column(
            &self,
            _outline_view: &NSOutlineView,
            _table_column: Option<&NSTableColumn>,
            _item: &AnyObject,
        ) -> bool {
            false
        }
    }
);

impl JsonOutlineCoordinator {
    fn new(mtm: MainThreadMarker, tree: JsonTree) -> Retained<Self> {
        let items = (0..tree.len())
            .map(|id| JsonOutlineItem::new(mtm, id))
            .collect();
        let this = mtm
            .alloc::<Self>()
            .set_ivars(OutlineCoordinatorIvars { tree, items });
        unsafe { objc2::msg_send![super(this), init] }
    }
}

/// 构建原生只读 JSON 树形预览视图（根视图为 `NSScrollView`，文档视图为 `NSOutlineView`）。
pub fn build(mtm: MainThreadMarker, source: &str) -> Result<super::Preview, String> {
    let tree = JsonTree::parse(source)?;
    let node_count = tree.len();
    let coordinator = JsonOutlineCoordinator::new(mtm, tree);

    let outline = NSOutlineView::initWithFrame(mtm.alloc::<NSOutlineView>(), NSRect::ZERO);
    outline.setRowHeight(29.0);
    outline.setUsesAlternatingRowBackgroundColors(true);

    let columns = [
        ("key", "字段 / 节点", 300.0),
        ("type", "类型", 115.0),
        ("value", "值", 430.0),
    ];
    let mut first_col: Option<Retained<NSTableColumn>> = None;
    for (id, title, width) in columns {
        let col = NSTableColumn::initWithIdentifier(
            mtm.alloc::<NSTableColumn>(),
            &NSString::from_str(id),
        );
        col.setTitle(&NSString::from_str(title));
        col.setWidth(width);
        col.setEditable(false);
        outline.addTableColumn(&col);
        if first_col.is_none() {
            first_col = Some(col);
        }
    }
    if let Some(col) = first_col {
        unsafe { outline.setOutlineTableColumn(Some(&col)) };
    }

    // `coordinator` 由返回的 `Preview._owner` 强持有，生命周期覆盖整个视图存在期。
    unsafe {
        outline.setDataSource(Some(ProtocolObject::from_ref(&*coordinator)));
        outline.setDelegate(Some(ProtocolObject::from_ref(&*coordinator)));
    }
    outline.reloadData();

    if node_count <= MAX_AUTO_EXPAND_NODES {
        unsafe { outline.expandItem_expandChildren(None, true) };
    } else if let Some(root_item) = coordinator.ivars().items.first() {
        unsafe { outline.expandItem(Some(root_item)) };
    }

    let scroll = NSScrollView::initWithFrame(mtm.alloc::<NSScrollView>(), NSRect::ZERO);
    scroll.setHasVerticalScroller(true);
    scroll.setHasHorizontalScroller(true);
    scroll.setAutohidesScrollers(true);
    scroll.setDocumentView(Some(&outline));

    Ok(super::Preview {
        view: Retained::into_super(scroll),
        _owner: Box::new(coordinator),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_object_array_and_empty_containers() {
        let src = r#"{"name":"项目","items":[1,2],"empty_obj":{},"empty_arr":[]}"#;
        let tree = JsonTree::parse(src).expect("should parse valid json");
        let root = tree.root();
        assert_eq!(root.key, "根节点");
        assert_eq!(root.kind, JsonKind::Object);
        assert_eq!(root.value, "4 项");
        assert_eq!(root.children.len(), 4);

        let keys: Vec<&str> = root
            .children
            .iter()
            .map(|&id| tree.node(id).unwrap().key.as_str())
            .collect();
        assert_eq!(keys, vec!["empty_arr", "empty_obj", "items", "name"]);

        let empty_arr = tree.node(root.children[0]).unwrap();
        assert_eq!(empty_arr.kind, JsonKind::Array);
        assert_eq!(empty_arr.value, "0 项");
        assert!(empty_arr.children.is_empty());

        let empty_obj = tree.node(root.children[1]).unwrap();
        assert_eq!(empty_obj.kind, JsonKind::Object);
        assert_eq!(empty_obj.value, "0 项");
        assert!(empty_obj.children.is_empty());

        let items = tree.node(root.children[2]).unwrap();
        assert_eq!(items.kind, JsonKind::Array);
        assert_eq!(items.value, "2 项");
        assert_eq!(tree.node(items.children[0]).unwrap().key, "[0]");
        assert_eq!(tree.node(items.children[0]).unwrap().value, "1");
        assert_eq!(tree.node(items.children[1]).unwrap().key, "[1]");
        assert_eq!(tree.node(items.children[1]).unwrap().value, "2");
    }

    #[test]
    fn parses_scalar_roots_bool_null_escapes_and_chinese() {
        let s = JsonTree::parse(r#""你好\n\"世界\"\u4e2d\u6587""#).expect("scalar string");
        assert_eq!(s.root().kind, JsonKind::String);
        assert_eq!(s.root().value, "你好\n\"世界\"中文");

        let n = JsonTree::parse("-42.5").expect("scalar number");
        assert_eq!(n.root().kind, JsonKind::Number);
        assert_eq!(n.root().value, "-42.5");

        let b_true = JsonTree::parse("true").expect("scalar bool true");
        assert_eq!(b_true.root().kind, JsonKind::Boolean);
        assert_eq!(b_true.root().value, "true");

        let b_false = JsonTree::parse("false").expect("scalar bool false");
        assert_eq!(b_false.root().kind, JsonKind::Boolean);
        assert_eq!(b_false.root().value, "false");

        let null_tree = JsonTree::parse("null").expect("scalar null");
        assert_eq!(null_tree.root().kind, JsonKind::Null);
        assert_eq!(null_tree.root().value, "null");
    }

    #[test]
    fn parses_chinese_keys_and_escaped_keys() {
        let src = r#"{"中文键":"第一行\t第二列","a\\b":false,"空值":null}"#;
        let tree = JsonTree::parse(src).expect("chinese and escaped keys");
        let root = tree.root();
        assert_eq!(root.children.len(), 3);

        let children: Vec<(&str, JsonKind, &str)> = root
            .children
            .iter()
            .map(|&id| {
                let n = tree.node(id).unwrap();
                (n.key.as_str(), n.kind, n.value.as_str())
            })
            .collect();
        assert_eq!(
            children,
            vec![
                ("a\\b", JsonKind::Boolean, "false"),
                ("中文键", JsonKind::String, "第一行\t第二列"),
                ("空值", JsonKind::Null, "null"),
            ]
        );
    }

    #[test]
    fn rejects_empty_and_invalid_json_with_chinese_errors() {
        for bad in [
            "",
            "   \n\t ",
            "{",
            "{\"a\":1,}",
            "{\"a\":1} trailing",
            "undefined",
        ] {
            let err = JsonTree::parse(bad).expect_err("should fail on invalid json");
            assert!(
                err.contains("JSON"),
                "error should be descriptive in Chinese: {err}"
            );
        }
    }

    #[test]
    fn rejects_excessive_nesting_depth() {
        let depth_over_max = MAX_DEPTH + 2;
        let mut s = String::with_capacity(depth_over_max * 2);
        for _ in 0..depth_over_max {
            s.push('[');
        }
        s.push('1');
        for _ in 0..depth_over_max {
            s.push(']');
        }
        let err = JsonTree::parse(&s).expect_err("should reject deep array");
        assert!(err.contains("嵌套层数过深"), "unexpected err: {err}");

        // Exceeds serde_json's 128 recursion limit as well.
        let very_deep = format!("{}1{}", "[".repeat(200), "]".repeat(200));
        let err_deep = JsonTree::parse(&very_deep).expect_err("should reject very deep array");
        assert!(
            err_deep.contains("嵌套层数过深"),
            "unexpected err: {err_deep}"
        );
    }

    #[test]
    fn rejects_oversized_input_and_excessive_nodes() {
        let huge = format!("\"{}\"", "a".repeat(MAX_INPUT_BYTES + 1));
        let err = JsonTree::parse(&huge).expect_err("should reject oversized input");
        assert!(err.contains("过大"), "unexpected err: {err}");

        // Build an array with MAX_NODES + 5 elements.
        let mut many = String::with_capacity((MAX_NODES + 5) * 2 + 2);
        many.push('[');
        for i in 0..=MAX_NODES {
            if i > 0 {
                many.push(',');
            }
            many.push('1');
        }
        many.push(']');
        let err_nodes = JsonTree::parse(&many).expect_err("should reject too many nodes");
        assert!(
            err_nodes.contains("节点数量过多"),
            "unexpected err: {err_nodes}"
        );
    }

    #[test]
    fn truncates_long_display_strings_safely() {
        let long = "汉".repeat(MAX_CELL_DISPLAY_CHARS + 50);
        let displayed = truncate_for_display(&long);
        assert_eq!(displayed.chars().count(), MAX_CELL_DISPLAY_CHARS + 1);
        assert!(displayed.ends_with('…'));
    }
}
