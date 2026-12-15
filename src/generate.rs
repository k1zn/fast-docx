use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use rdocx::{
    BodyItemRef, ContentLocation, Document, DocumentFragment, FragmentConflictPolicy,
    HtmlImageResource, StoryKind,
};

use crate::metadata;
use crate::package::{Package, open_shared};
use crate::story::Story;
use crate::{Output, read_json, read_text};

pub fn create(
    source: &Path,
    output: &Output,
    template_path: Option<&Path>,
    insert: bool,
    images: Option<&Path>,
) -> Result<()> {
    let markdown = read_text(source)?;
    let mut image_files = Vec::new();
    if let Some(mapping) = images {
        let paths: BTreeMap<String, String> = read_json(mapping)?;
        for (url, filename) in paths {
            ensure!(
                mime_guess::from_path(&filename)
                    .first_raw()
                    .is_some_and(|kind| kind.starts_with("image/")),
                "Unsupported image file extension: {filename}"
            );
            let path = mapping
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .join(&filename);
            let data =
                fs::read(&path).with_context(|| format!("reading image {}", path.display()))?;
            image_files.push((url, filename, data));
        }
    }
    let resources: Vec<_> = image_files
        .iter()
        .map(|(url, name, bytes)| HtmlImageResource {
            source: url,
            filename: name,
            bytes,
        })
        .collect();
    let template = template_path
        .map(|path| load_template(path, insert))
        .transpose()?;
    let converted = Document::from_markdown_with_options(&markdown, template.as_ref(), &resources)?;
    ensure!(
        converted.diagnostics.is_empty(),
        "{}",
        converted
            .diagnostics
            .into_iter()
            .map(|diagnostic| format!("{}: {}", diagnostic.location, diagnostic.message))
            .collect::<Vec<_>>()
            .join("\n")
    );
    let mut document = if insert {
        let mut template = template.context("--insert-body requires --template")?;
        insert_body(&mut template, &converted.document)?;
        template
    } else {
        converted.document
    };

    let mut package = Package::from_bytes(document.to_bytes()?)?;
    let changes = metadata::creation_changes(&mut package)?;
    output.save(package, changes)
}

fn load_template(path: &Path, insert: bool) -> Result<Document> {
    let mut bytes = Vec::new();
    open_shared(path)?.read_to_end(&mut bytes)?;
    if insert {
        let mut package = Package::from_bytes(&bytes)?;
        let name = package.main_part()?;
        let text = package.xml(&name)?;
        let xml = roxmltree::Document::parse(&text)?;
        Story::main(&xml)?.validate_body_marker()?;
    }
    Document::from_bytes(&bytes).with_context(|| format!("reading template {}", path.display()))
}

fn insert_body(template: &mut Document, generated: &Document) -> Result<()> {
    let index = template.body_items().position(|item| matches!(item, BodyItemRef::Paragraph(paragraph) if paragraph.text() == "{{body}}"))
        .context("rdocx could not locate the {{body}} paragraph")?;
    ensure!(
        template.remove_content(index),
        "rdocx could not remove the {{{{body}}}} paragraph"
    );
    if let Some(start) = generated.direct_body_item_location(0)? {
        let end = ContentLocation::end(start.story().clone());
        let fragment = DocumentFragment::from_range(generated, &start, &end, false)?;
        let destination = if let Some(location) = template.direct_body_item_location(index)? {
            location
        } else {
            let body = template
                .stories()?
                .into_iter()
                .find(|story| story.kind() == StoryKind::Body)
                .context("rdocx could not locate the destination body")?;
            ContentLocation::end(body)
        };
        template.import_fragment(
            &destination,
            &fragment,
            FragmentConflictPolicy::for_insert_document(None),
        )?;
    }
    Ok(())
}
