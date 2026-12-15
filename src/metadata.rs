use std::collections::HashSet;
use std::env;
use std::io::{Read, Seek};

use anyhow::{Context, Result, ensure};
use chrono::{SecondsFormat, Utc};
use roxmltree::Document;

use crate::package::{CONTENT_TYPES, CT, Changes, Package, REL, RELATIONSHIPS, part_name};
use crate::xml::{append_children, escape, splice, tag};

const CORE: &str = "http://schemas.openxmlformats.org/package/2006/metadata/core-properties";
const DC: &str = "http://purl.org/dc/elements/1.1/";
const DCTERMS: &str = "http://purl.org/dc/terms/";
const EXTENDED: &str = "http://schemas.openxmlformats.org/officeDocument/2006/extended-properties";

struct MetadataPart {
    default_path: &'static str,
    relation_type: &'static str,
    content_type: &'static str,
    namespace: &'static str,
    root_tag: &'static str,
}

const CORE_PART: MetadataPart = MetadataPart {
    default_path: "docProps/core.xml",
    relation_type: "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties",
    content_type: "application/vnd.openxmlformats-package.core-properties+xml",
    namespace: CORE,
    root_tag: "coreProperties",
};
const APP_PART: MetadataPart = MetadataPart {
    default_path: "docProps/app.xml",
    relation_type: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties",
    content_type: "application/vnd.openxmlformats-officedocument.extended-properties+xml",
    namespace: EXTENDED,
    root_tag: "Properties",
};

fn username() -> String {
    ["LOGNAME", "USER", "LNAME", "USERNAME"]
        .iter()
        .find_map(|name| env::var(name).ok().filter(|value| !value.is_empty()))
        .unwrap_or_else(whoami::username)
}

pub fn creation_changes<R: Read + Seek>(package: &mut Package<R>) -> Result<Changes> {
    let relations = package.xml(RELATIONSHIPS)?;
    let types = package.xml(CONTENT_TYPES)?;
    let relation_xml = Document::parse(&relations)?;
    let type_xml = Document::parse(&types)?;
    let mut relation_children = String::new();
    let mut type_children = String::new();
    let mut ids: HashSet<_> = relation_xml
        .root_element()
        .children()
        .filter_map(|node| node.attribute("Id").map(str::to_owned))
        .collect();
    let mut changes = Changes::new();

    for part in [CORE_PART, APP_PART] {
        let relation = relation_xml.root_element().children().find(|node| {
            tag(*node, REL, "Relationship") && node.attribute("Type") == Some(part.relation_type)
        });
        let (name, source) = if let Some(relation) = relation {
            ensure!(
                relation.attribute("TargetMode") != Some("External"),
                "Unexpected external relationship for metadata"
            );
            let name = part_name(relation.attribute("Target").context("missing Target")?)?;
            let source = package.xml(&name)?;
            (name, source)
        } else {
            let name = part.default_path;
            ensure!(
                !package.has_part(name),
                "Unregistered metadata part: {name}"
            );
            let id = (1..)
                .map(|number| format!("rId{number}"))
                .find(|id| ids.insert(id.clone()))
                .unwrap();
            relation_children.push_str(&format!(
                r#"<Relationship xmlns="{REL}" Id="{id}" Type="{}" Target="{name}"/>"#,
                part.relation_type
            ));
            let registered = type_xml.root_element().children().any(|node| {
                tag(node, CT, "Override")
                    && node
                        .attribute("PartName")
                        .is_some_and(|path| path.strip_prefix('/') == Some(name))
            });
            if !registered {
                type_children.push_str(&format!(
                    r#"<Override xmlns="{CT}" PartName="/{name}" ContentType="{}"/>"#,
                    part.content_type
                ));
            }
            let source = format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><{} xmlns="{}"/>"#,
                part.root_tag, part.namespace
            );
            (name.to_owned(), source)
        };
        let updated = if part.namespace == CORE {
            let user = escape(&username());
            let now = Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true);
            let date = |tag: &str| {
                format!(
                    r#"<dcterms:{tag} xmlns:dcterms="{DCTERMS}" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:type="dcterms:W3CDTF">{now}</dcterms:{tag}>"#
                )
            };
            properties(
                &source,
                &part,
                [
                    (
                        DC,
                        "creator",
                        format!(r#"<creator xmlns="{DC}">{user}</creator>"#),
                    ),
                    (
                        CORE,
                        "lastModifiedBy",
                        format!(r#"<lastModifiedBy xmlns="{CORE}">{user}</lastModifiedBy>"#),
                    ),
                    (
                        CORE,
                        "revision",
                        format!(r#"<revision xmlns="{CORE}">1</revision>"#),
                    ),
                    (DCTERMS, "created", date("created")),
                    (DCTERMS, "modified", date("modified")),
                    (CORE, "lastPrinted", String::new()),
                ],
            )?
        } else {
            let fields = [
                ("Application", "Microsoft® Word LTSC"),
                ("AppVersion", "16.0000"),
                ("TotalTime", "0"),
            ];
            properties(
                &source,
                &part,
                fields.map(|(name, value)| {
                    (
                        EXTENDED,
                        name,
                        format!(r#"<{name} xmlns="{EXTENDED}">{value}</{name}>"#),
                    )
                }),
            )?
        };
        changes.insert(name, updated);
    }
    if !relation_children.is_empty() {
        changes.insert(
            RELATIONSHIPS.into(),
            splice(
                &relations,
                vec![append_children(
                    &relations,
                    relation_xml.root_element(),
                    &relation_children,
                )],
            ),
        );
    }
    if !type_children.is_empty() {
        changes.insert(
            CONTENT_TYPES.into(),
            splice(
                &types,
                vec![append_children(
                    &types,
                    type_xml.root_element(),
                    &type_children,
                )],
            ),
        );
    }
    Ok(changes)
}

fn properties<const N: usize>(
    source: &str,
    part: &MetadataPart,
    fields: [(&str, &str, String); N],
) -> Result<String> {
    let document = Document::parse(source)?;
    let root = document.root_element();
    ensure!(
        tag(root, part.namespace, part.root_tag),
        "Invalid metadata root element"
    );
    let mut edits = Vec::new();
    let mut children = String::new();
    for (namespace, name, replacement) in fields {
        if let Some(node) = root.children().find(|node| tag(*node, namespace, name)) {
            edits.push((node.range(), replacement));
        } else {
            children.push_str(&replacement);
        }
    }
    if !children.is_empty() {
        edits.push(append_children(source, root, &children));
    }
    Ok(splice(source, edits))
}
