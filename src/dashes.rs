use std::io::{Read, Seek};
use std::sync::LazyLock;

use anyhow::{Context, Result};
use regex::Regex;
use roxmltree::Document;

use crate::package::{Changes, Package};
use crate::xml::{WORD, element_content_range, splice};

const STRICT_WORD: &str = "http://purl.oclc.org/ooxml/wordprocessingml/main";
const TEXT_NAMESPACES: &[&str] = &[
    WORD,
    STRICT_WORD,
    "http://schemas.openxmlformats.org/drawingml/2006/main",
    "http://purl.oclc.org/ooxml/drawingml/main",
    "http://schemas.openxmlformats.org/officeDocument/2006/math",
    "http://purl.oclc.org/ooxml/officeDocument/math",
];

// Match XML comments, processing instructions and CDATA before looking for text references.
static DASH_OR_MARKUP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)<!--.*?-->|<\?.*?\?>|<!\[CDATA\[.*?\]\]>|—|&#(?:0*8212|x0*2014);").unwrap()
});

pub fn normalize<R: Read + Seek>(package: &mut Package<R>, changes: &mut Changes) -> Result<()> {
    let main = package.main_part()?;
    let other_parts = package.parts_with_content_type_suffixes(&[
        ".wordprocessingml.header+xml",
        ".wordprocessingml.footer+xml",
        ".wordprocessingml.footnotes+xml",
        ".wordprocessingml.endnotes+xml",
        ".wordprocessingml.comments+xml",
    ])?;

    for name in std::iter::once(main).chain(other_parts) {
        let original;
        let source = if let Some(edited) = changes.get(&name) {
            edited
        } else {
            original = package.xml(&name)?;
            &original
        };
        if !source.contains('—') && !source.contains("&#") {
            continue;
        }
        let xml = Document::parse(source).with_context(|| format!("parsing {name}"))?;
        if let Some(updated) = normalize_text(source, &xml) {
            changes.insert(name, updated);
        }
    }
    Ok(())
}

fn normalize_text(source: &str, xml: &Document<'_>) -> Option<String> {
    let mut changes = Vec::new();
    for node in xml.descendants().filter(|node| {
        let name = node.tag_name();
        name.name() == "t"
            && name
                .namespace()
                .is_some_and(|ns| TEXT_NAMESPACES.contains(&ns))
            && !node.children().any(|child| child.is_element())
    }) {
        let Some(range) = element_content_range(source, node) else {
            continue;
        };
        for token in DASH_OR_MARKUP.find_iter(&source[range.clone()]) {
            let value = token.as_str();
            let replacement = if value.starts_with("<![CDATA[") && value.contains('—') {
                value.replace('—', "–")
            } else if value.starts_with('<') {
                continue;
            } else {
                "–".to_owned()
            };
            changes.push((
                range.start + token.start()..range.start + token.end(),
                replacement,
            ));
        }
    }
    (!changes.is_empty()).then(|| splice(source, changes))
}
