use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{Cursor, Read, Seek, Write};
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use percent_encoding::percent_decode_str;
use roxmltree::Document;
use tempfile::NamedTempFile;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::xml::tag;

pub const REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
pub const CT: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
pub const RELATIONSHIPS: &str = "_rels/.rels";
pub const CONTENT_TYPES: &str = "[Content_Types].xml";
pub type Changes = BTreeMap<String, String>;

pub struct Package<R> {
    zip: ZipArchive<R>,
}

pub fn open_shared(path: &Path) -> Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Read a local copy even while another process has the document open.
        const SHARE_READ_WRITE_DELETE: u32 = 0x07;
        options.share_mode(SHARE_READ_WRITE_DELETE);
    }
    options
        .open(path)
        .with_context(|| format!("opening {}", path.display()))
}

pub fn part_name(target: &str) -> Result<String> {
    let decoded = percent_decode_str(target).decode_utf8()?;
    let mut segments = Vec::new();
    for segment in decoded.split('/') {
        match segment {
            "" | "." => (),
            ".." => ensure!(segments.pop().is_some(), "Invalid package path: {target}"),
            other => segments.push(other),
        }
    }
    ensure!(!segments.is_empty(), "Empty package path: {target}");
    Ok(segments.join("/"))
}

impl Package<File> {
    pub fn open(path: &Path) -> Result<Self> {
        Self::new(open_shared(path)?)
            .with_context(|| format!("reading DOCX package {}", path.display()))
    }
}

impl<T: AsRef<[u8]>> Package<Cursor<T>> {
    pub fn from_bytes(bytes: T) -> Result<Self> {
        Self::new(Cursor::new(bytes))
    }
}

impl<R: Read + Seek> Package<R> {
    fn new(reader: R) -> Result<Self> {
        Ok(Self {
            zip: ZipArchive::new(reader)?,
        })
    }

    pub fn has_part(&self, name: &str) -> bool {
        self.zip.index_for_name(name).is_some()
    }

    pub fn xml(&mut self, name: &str) -> Result<String> {
        let mut bytes = Vec::new();
        self.zip
            .by_name(name)
            .with_context(|| format!("reading package part {name}"))?
            .read_to_end(&mut bytes)?;
        decode_xml(bytes).with_context(|| format!("decoding {name}"))
    }

    pub fn main_part(&mut self) -> Result<String> {
        let source = self.xml(RELATIONSHIPS)?;
        let xml = Document::parse(&source)?;
        let relation = xml
            .root_element()
            .children()
            .find(|node| {
                tag(*node, REL, "Relationship")
                    && node
                        .attribute("Type")
                        .is_some_and(|kind| kind.ends_with("/officeDocument"))
            })
            .context("Expected a DOCX with a WordprocessingML main body")?;
        ensure!(
            relation.attribute("TargetMode") != Some("External"),
            "Unexpected external WordprocessingML main body"
        );
        part_name(relation.attribute("Target").context("missing Target")?)
    }

    pub fn parts_with_content_type_suffixes(&mut self, suffixes: &[&str]) -> Result<Vec<String>> {
        let source = self.xml(CONTENT_TYPES)?;
        let xml = Document::parse(&source)?;
        xml.root_element()
            .children()
            .filter(|node| {
                tag(*node, CT, "Override")
                    && node
                        .attribute("ContentType")
                        .is_some_and(|kind| suffixes.iter().any(|suffix| kind.ends_with(suffix)))
            })
            .map(|node| part_name(node.attribute("PartName").context("missing PartName")?))
            .collect()
    }

    pub fn save(mut self, output: &Path, mut changes: Changes) -> Result<()> {
        ensure!(
            output
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("docx")),
            "Output must have a .docx extension"
        );
        ensure!(
            !output.exists(),
            "Output already exists: {}",
            output.display()
        );
        if self.zip.file_names_raw().any(|name| {
            name.get(..15)
                .is_some_and(|head| head.eq_ignore_ascii_case(b"_xmlsignatures/"))
        }) || self
            .xml(RELATIONSHIPS)?
            .contains("/digital-signature/origin")
        {
            bail!("Editing a digitally signed DOCX invalidates its signature");
        }
        let parent = output
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let mut temporary = NamedTempFile::new_in(parent)
            .with_context(|| format!("creating a temporary file in {}", parent.display()))?;
        let mut writer = ZipWriter::new(temporary.as_file_mut());
        writer.set_raw_comment(self.zip.comment().into())?;
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .compression_level(Some(3));
        for index in 0..self.zip.len() {
            let entry = self.zip.by_index_raw(index)?;
            if let Some((name, text)) = entry
                .name()
                .ok()
                .and_then(|name| changes.remove(name.as_ref()).map(|text| (name, text)))
            {
                writer.start_file(name, options)?;
                writer.write_all(text.as_bytes())?;
            } else {
                writer.raw_copy_file(entry)?;
            }
        }
        for (name, text) in changes {
            writer.start_file(&name, options)?;
            writer.write_all(text.as_bytes())?;
        }
        writer.finish()?.flush()?;
        temporary
            .persist_noclobber(output)
            .with_context(|| format!("saving {}", output.display()))?;
        Ok(())
    }
}

fn decode_xml(bytes: Vec<u8>) -> Result<String> {
    let (binary, little_endian) = match bytes.as_slice() {
        [0xff, 0xfe, rest @ ..] => (rest, true),
        [0xfe, 0xff, rest @ ..] => (rest, false),
        [b'<', 0x00, ..] => (bytes.as_slice(), true),
        [0x00, b'<', ..] => (bytes.as_slice(), false),
        _ => return Ok(String::from_utf8(bytes)?),
    };
    ensure!(binary.len().is_multiple_of(2), "Truncated UTF-16 XML");
    let units: Vec<_> = binary
        .chunks_exact(2)
        .map(|pair| {
            let octets = [pair[0], pair[1]];
            if little_endian {
                u16::from_le_bytes(octets)
            } else {
                u16::from_be_bytes(octets)
            }
        })
        .collect();
    let mut text = String::from_utf16(&units)?;
    if let Some(declaration) = text.strip_prefix("<?xml ").and_then(|xml| xml.find("?>")) {
        // The modified part will be written as UTF-8. An XML declaration is optional.
        text.replace_range(..declaration + "<?xml ".len() + "?>".len(), "");
    }
    Ok(text)
}
