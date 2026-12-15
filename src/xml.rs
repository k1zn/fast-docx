use std::ops::Range;

use roxmltree::Node;

pub const WORD: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
pub const XML: &str = "http://www.w3.org/XML/1998/namespace";

pub fn tag(node: Node<'_, '_>, namespace: &str, name: &str) -> bool {
    node.has_tag_name((namespace, name))
}

pub fn word(node: Node<'_, '_>, name: &str) -> bool {
    tag(node, WORD, name)
}

pub fn escape(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => output.push_str("&amp;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            '"' => output.push_str("&quot;"),
            '\'' => output.push_str("&apos;"),
            _ => output.push(c),
        }
    }
    output
}

pub type Splice = (Range<usize>, String);

/// Copy the original bytes between XML edits, including namespace and producer data.
pub fn splice(source: &str, mut changes: Vec<Splice>) -> String {
    changes.sort_by_key(|(range, _)| range.start);
    let mut output = String::with_capacity(source.len());
    let mut position = 0;
    for (range, replacement) in changes {
        output.push_str(&source[position..range.start]);
        output.push_str(&replacement);
        position = range.end;
    }
    output.push_str(&source[position..]);
    output
}

fn opening_end(element: &str) -> usize {
    let mut quote = None;
    for (index, byte) in element.bytes().enumerate() {
        match (quote, byte) {
            (Some(current), next) if current == next => quote = None,
            (None, b'\'' | b'"') => quote = Some(byte),
            (None, b'>') => return index,
            _ => (),
        }
    }
    unreachable!("an element from parsed XML has an opening tag")
}

fn qualified_name(opening: &str) -> &str {
    opening[1..]
        .split(|c: char| c.is_ascii_whitespace() || c == '/')
        .next()
        .unwrap()
}

pub fn element_content_range(source: &str, node: Node<'_, '_>) -> Option<Range<usize>> {
    let range = node.range();
    let raw = &source[range.clone()];
    let close = raw.rfind("</")?;
    Some(range.start + opening_end(raw) + 1..range.start + close)
}

pub fn append_children(source: &str, node: Node<'_, '_>, children: &str) -> Splice {
    let range = node.range();
    let raw = &source[range.clone()];
    let opening_end = opening_end(raw);
    let opening = &raw[..opening_end];
    if let Some(opening) = opening.strip_suffix('/') {
        let name = qualified_name(opening);
        return (range, format!("{opening}>{children}</{name}>"));
    }
    let closing = range.start + raw.rfind("</").unwrap();
    (closing..closing, children.to_owned())
}

pub fn replace_run_text(source: &str, node: Node<'_, '_>, content: &str) -> Splice {
    let range = node.range();
    let raw = &source[range.clone()];
    let opening_end = opening_end(raw);
    let opening = &raw[..opening_end];
    let mut opening = opening.strip_suffix('/').unwrap_or(opening).to_owned();
    if content.trim() != content {
        if let Some(space) = node.attribute_node((XML, "space")) {
            let value = space.range_value();
            opening.replace_range(
                value.start - range.start..value.end - range.start,
                "preserve",
            );
        } else {
            opening.push_str(" xml:space=\"preserve\"");
        }
    }
    let name = qualified_name(&opening);
    (range, format!("{opening}>{}</{name}>", escape(content)))
}
