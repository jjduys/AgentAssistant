use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSColor, NSFont, NSFontAttributeName, NSFontWeightRegular, NSForegroundColorAttributeName,
    NSTextView,
};
use objc2_foundation::{NSRange, NSSize, NSString};

#[derive(Debug, PartialEq, Clone, Copy)]
enum Style {
    Body,
    Heading(usize),
    Bold,
    Code,
}
#[derive(Debug, PartialEq)]
struct Span {
    text: String,
    style: Style,
}
const MAX_SPANS: usize = 200_000;
fn push(out: &mut Vec<Span>, text: &str, style: Style) -> Result<(), String> {
    if !text.is_empty() {
        if out.len() >= MAX_SPANS {
            return Err("Markdown 格式片段过多，无法预览".into());
        }
        out.push(Span {
            text: text.into(),
            style,
        });
    }
    Ok(())
}
fn inline(s: &str, base: Style, out: &mut Vec<Span>) -> Result<(), String> {
    // Collect delimiters in one pass; indices always point at ASCII boundaries.
    let bytes = s.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let len = if bytes[i] == b'`' {
            1
        } else if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'*') {
            2
        } else {
            i += 1;
            continue;
        };
        if tokens.len() >= MAX_SPANS * 2 {
            return Err("Markdown 标记过多，无法预览".into());
        }
        tokens.push((i, len));
        i += len;
    }
    let mut next = vec![None; tokens.len()];
    let (mut code, mut bold) = (None, None);
    for j in (0..tokens.len()).rev() {
        let slot = if tokens[j].1 == 1 {
            &mut code
        } else {
            &mut bold
        };
        next[j] = *slot;
        *slot = Some(j);
    }
    let (mut cursor, mut j) = (0, 0);
    while j < tokens.len() {
        let (pos, len) = tokens[j];
        push(out, &s[cursor..pos], base)?;
        if let Some(end_j) = next[j] {
            let end = tokens[end_j].0;
            if end > pos + len {
                push(
                    out,
                    &s[pos + len..end],
                    if len == 1 { Style::Code } else { Style::Bold },
                )?;
                cursor = end + len;
                j = end_j + 1;
                continue;
            }
        }
        push(out, &s[pos..pos + len], base)?;
        cursor = pos + len;
        j += 1;
    }
    push(out, &s[cursor..], base)
}
fn parse(source: &str) -> Result<Vec<Span>, String> {
    if source.len() > 4 * 1024 * 1024 {
        return Err("Markdown 内容过大，无法预览".into());
    }
    let mut out: Vec<Span> = Vec::new();
    let mut fence: Option<(usize, usize)> = None;
    for line in source.split_inclusive('\n') {
        let body = line.strip_suffix('\n').unwrap_or(line);
        let trimmed = body.trim_start_matches([' ', '\t']);
        let ticks = trimmed.bytes().take_while(|b| *b == b'`').count();
        if let Some((width, opening)) = fence {
            if ticks >= width && trimmed[ticks..].trim().is_empty() {
                out[opening].text.clear();
                fence = None;
            } else {
                push(&mut out, line, Style::Code)?;
            }
            continue;
        }
        if ticks >= 3 {
            let opening = out.len();
            push(&mut out, line, Style::Code)?;
            fence = Some((ticks, opening));
            continue;
        }
        let indent = body.len() - trimmed.len();
        let hashes = trimmed.bytes().take_while(|b| *b == b'#').count();
        let (content, style) =
            if (1..=6).contains(&hashes) && trimmed.as_bytes().get(hashes) == Some(&b' ') {
                push(&mut out, &body[..indent], Style::Body)?;
                (&trimmed[hashes + 1..], Style::Heading(hashes))
            } else if trimmed.starts_with("- ")
                || trimmed.starts_with("* ")
                || trimmed.starts_with("+ ")
            {
                push(&mut out, &body[..indent], Style::Body)?;
                push(&mut out, "• ", Style::Body)?;
                (&trimmed[2..], Style::Body)
            } else {
                (body, Style::Body)
            };
        inline(content, style, &mut out)?;
        if line.ends_with('\n') {
            push(&mut out, "\n", style)?;
        }
    }
    Ok(out)
}
pub fn build(mtm: MainThreadMarker, source: &str) -> Result<super::Preview, String> {
    let spans = parse(source)?;
    let scroll = NSTextView::scrollableTextView(mtm);
    let text = scroll
        .documentView()
        .and_then(|v| v.downcast::<NSTextView>().ok())
        .ok_or("无法创建 Markdown 阅读视图")?;
    text.setEditable(false);
    text.setSelectable(true);
    text.setTextContainerInset(NSSize::new(30.0, 24.0));
    let full: String = spans.iter().map(|s| s.text.as_str()).collect();
    text.setString(&NSString::from_str(&full));
    let storage = unsafe { text.textStorage() }.ok_or("无法创建 Markdown 文本存储")?;
    storage.beginEditing();
    unsafe {
        storage.addAttribute_value_range(
            NSForegroundColorAttributeName,
            &NSColor::labelColor(),
            NSRange::new(0, full.encode_utf16().count()),
        );
    }
    let mut offset = 0;
    for span in spans {
        let len = span.text.encode_utf16().count();
        let font = match span.style {
            Style::Body => NSFont::systemFontOfSize(15.0),
            Style::Heading(n) => NSFont::boldSystemFontOfSize((30 - n * 3) as f64),
            Style::Bold => NSFont::boldSystemFontOfSize(15.0),
            Style::Code => {
                NSFont::monospacedSystemFontOfSize_weight(13.0, unsafe { NSFontWeightRegular })
            }
        };
        unsafe {
            storage.addAttribute_value_range(NSFontAttributeName, &font, NSRange::new(offset, len));
        }
        offset += len;
    }
    storage.endEditing();
    Ok(super::Preview {
        view: objc2::rc::Retained::into_super(scroll),
        _owner: Box::new(()),
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unicode_and_code() {
        let p = parse("# 中文😀\n  - **粗体** `**码**`\n```\n**原文**\n```\n").unwrap();
        assert!(p
            .iter()
            .any(|s| s.text == "中文😀" && s.style == Style::Heading(1)));
        assert!(p
            .iter()
            .any(|s| s.text == "**码**" && s.style == Style::Code));
        assert!(p
            .iter()
            .any(|s| s.text == "**原文**\n" && s.style == Style::Code));
    }
    #[test]
    fn unclosed() {
        let p = parse("未闭合 **粗 `码\n```\n尾").unwrap();
        assert_eq!(
            p.iter().map(|s| s.text.as_str()).collect::<String>(),
            "未闭合 **粗 `码\n```\n尾"
        );
    }
    #[test]
    fn fence_width_and_unclosed() {
        let p = parse("````rust\n```\n**原样**\n````\n尾\n").unwrap();
        assert_eq!(
            p.iter().map(|s| s.text.as_str()).collect::<String>(),
            "```\n**原样**\n尾\n"
        );
        assert!(p
            .iter()
            .any(|s| s.text == "```\n" && s.style == Style::Code));
        let p = parse("````\n```\n末尾").unwrap();
        assert_eq!(
            p.iter().map(|s| s.text.as_str()).collect::<String>(),
            "````\n```\n末尾"
        );
    }
    #[test]
    fn dense_markers_and_span_limit() {
        assert!(parse(&format!("x{}", "`".repeat(400_002))).is_err());
        assert!(parse(&format!("```\n{}", "x\n".repeat(200_001))).is_err());
        let p = parse(&format!("{}结束", "**".repeat(10_000))).unwrap();
        assert!(p
            .iter()
            .map(|s| s.text.as_str())
            .collect::<String>()
            .ends_with("结束"));
    }
    #[test]
    fn limit() {
        assert!(parse(&"x".repeat(4 * 1024 * 1024 + 1)).is_err());
    }
}
