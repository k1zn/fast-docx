#![forbid(unsafe_code)]

mod generate;
mod metadata;
mod package;
mod story;
mod xml;

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand};
use roxmltree::Document;
use serde::{Deserialize, Serialize};
use unicode_casefold::UnicodeCaseFold;

use package::{Changes, Package};
use story::Story;
use xml::{tag, word};

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Create a Word document from Markdown.
    Create {
        source: PathBuf,
        output: PathBuf,
        /// Reuse a DOCX's styles and page settings.
        #[arg(long)]
        template: Option<PathBuf>,
        /// Keep the template body and insert at a standalone {{body}} marker.
        #[arg(long, requires = "template")]
        insert_body: bool,
        /// JSON mapping image URLs to local paths relative to this JSON file.
        #[arg(long)]
        images: Option<PathBuf>,
    },
    /// Output main-story paragraphs as JSON Lines.
    Inspect {
        source: PathBuf,
        #[arg(long, default_value = "")]
        contains: String,
        /// Maximum results. Zero returns every match.
        #[arg(long, default_value_t = 50)]
        limit: usize,
    },
    /// Fill named fields in the body and in headers or footers.
    Fill {
        source: PathBuf,
        output: PathBuf,
        #[arg(long)]
        json: PathBuf,
    },
    /// Apply exact text replacements to paragraphs in an existing document.
    Patch {
        source: PathBuf,
        output: PathBuf,
        #[arg(long)]
        json: PathBuf,
    },
}

#[derive(Serialize)]
struct Inspection<'a> {
    id: String,
    style: Option<&'a str>,
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    id: String,
    old: String,
    new: String,
}

fn read_text(path: &Path) -> Result<String> {
    let text = fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    Ok(text
        .strip_prefix('\u{feff}')
        .map(str::to_owned)
        .unwrap_or(text))
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    serde_json::from_str(&read_text(path)?).with_context(|| format!("parsing {}", path.display()))
}

fn single_line(text: &str) -> Result<()> {
    ensure!(
        text.chars()
            .all(|c| c >= ' ' && c != '\u{fffe}' && c != '\u{ffff}'),
        "Replacement values must be single-line XML strings"
    );
    Ok(())
}

fn inspect(source: &Path, contains: &str, limit: usize, mut out: impl Write) -> Result<()> {
    let mut package = Package::open(source)?;
    let name = package.main_part()?;
    let text = package.xml(&name)?;
    let xml = Document::parse(&text)?;
    let story = Story::main(&xml)?;
    let filter: String = contains.case_fold().collect();
    let mut count = 0;
    for (index, paragraph) in story.paragraphs().enumerate() {
        let text = story.visible_text(paragraph);
        if text.trim().is_empty()
            || (!filter.is_empty() && !text.case_fold().collect::<String>().contains(&filter))
        {
            continue;
        }
        let style = paragraph
            .children()
            .find(|node| word(*node, "pPr"))
            .and_then(|props| props.children().find(|node| word(*node, "pStyle")))
            .and_then(|style| style.attribute((xml::WORD, "val")));
        serde_json::to_writer(
            &mut out,
            &Inspection {
                id: format!("p{}", index + 1),
                style,
                text,
            },
        )?;
        writeln!(out)?;
        count += 1;
        if limit != 0 && count == limit {
            break;
        }
    }
    out.flush()?;
    Ok(())
}

fn fill(source: &Path, output: &Path, values: BTreeMap<String, String>) -> Result<()> {
    ensure!(
        !values.is_empty(),
        "Values JSON must map template field names to single-line strings"
    );
    for value in values.values() {
        single_line(value)?;
    }
    let mut package = Package::open(source)?;
    let main = package.main_part()?;
    let mut parts = vec![main.clone()];
    let content_types = package.xml(package::CONTENT_TYPES)?;
    let content_types = Document::parse(&content_types)?;
    for entry in content_types
        .root_element()
        .children()
        .filter(|n| tag(*n, package::CT, "Override"))
    {
        if entry
            .attribute("ContentType")
            .is_some_and(|kind| kind.ends_with(".header+xml") || kind.ends_with(".footer+xml"))
        {
            parts.push(package::part_name(
                entry.attribute("PartName").context("missing PartName")?,
            )?);
        }
    }

    let mut changes = Changes::new();
    let mut found = HashMap::new();
    for name in parts {
        let text = package.xml(&name)?;
        let xml = Document::parse(&text).with_context(|| format!("parsing {name}"))?;
        let mut story = if name == main {
            Story::main(&xml)?
        } else {
            Story::new(xml.root_element())
        };
        story
            .fill(&values, &mut found)
            .with_context(|| format!("in {name}"))?;
        if let Some(changed) = story.render(&text) {
            changes.insert(name, changed);
        }
    }
    let missing: Vec<_> = found
        .keys()
        .filter(|key| !values.contains_key(*key))
        .collect();
    let extra: Vec<_> = values
        .keys()
        .filter(|key| !found.contains_key(*key))
        .collect();
    ensure!(
        missing.is_empty() && extra.is_empty(),
        "Missing values: {missing:?}; fields absent from template: {extra:?}"
    );
    changes.extend(metadata::creation_changes(&mut package)?);
    package.save(output, changes)
}

fn patch(source: &Path, output: &Path, edits: Vec<Edit>) -> Result<()> {
    ensure!(
        !edits.is_empty(),
        "Patch JSON must contain a nonempty array of edits"
    );
    let mut package = Package::open(source)?;
    let name = package.main_part()?;
    let text = package.xml(&name)?;
    let xml = Document::parse(&text)?;
    let mut story = Story::main(&xml)?;
    let paragraphs: Vec<_> = story.paragraphs().collect();
    for edit in edits {
        single_line(&edit.old)?;
        single_line(&edit.new)?;
        let paragraph = edit
            .id
            .strip_prefix('p')
            .filter(|id| !id.starts_with('0') && id.bytes().all(|c| c.is_ascii_digit()))
            .and_then(|id| id.parse::<usize>().ok())
            .and_then(|id| id.checked_sub(1))
            .and_then(|index| paragraphs.get(index))
            .with_context(|| format!("Unknown paragraph {}", edit.id))?;
        story
            .patch(*paragraph, &edit.old, &edit.new)
            .with_context(|| format!("{}", edit.id))?;
    }
    let changes = story
        .render(&text)
        .map(|updated| (name, updated))
        .into_iter()
        .collect();
    package.save(output, changes)
}

fn run() -> Result<()> {
    match Cli::parse().command {
        Command::Create {
            source,
            output,
            template,
            insert_body,
            images,
        } => generate::create(
            &source,
            &output,
            template.as_deref(),
            insert_body,
            images.as_deref(),
        ),
        Command::Inspect {
            source,
            contains,
            limit,
        } => inspect(
            &source,
            &contains,
            limit,
            io::BufWriter::new(io::stdout().lock()),
        ),
        Command::Fill {
            source,
            output,
            json,
        } => fill(&source, &output, read_json(&json)?),
        Command::Patch {
            source,
            output,
            json,
        } => patch(&source, &output, read_json(&json)?),
    }
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error:#}");
            std::process::ExitCode::FAILURE
        }
    }
}
