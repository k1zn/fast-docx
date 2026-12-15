#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::Path;
use std::process::{Command, Output};

use rdocx::Document;
use serde_json::{Value, json};
use tempfile::tempdir;
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

const WORD: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const OFFICE_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn cli(directory: &Path, args: &[&str]) -> Output {
    let executable = std::env::var_os("FAST_DOCX_TEST_BIN")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_fast-docx").into());
    Command::new(executable)
        .current_dir(directory)
        .args(args)
        .env("LOGNAME", "fast-docx-test")
        .output()
        .unwrap()
}

fn successful(directory: &Path, args: &[&str]) -> String {
    let output = cli(directory, args);
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn archive_parts(bytes: Vec<u8>) -> BTreeMap<String, Vec<u8>> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
    (0..archive.len())
        .map(|index| {
            let mut file = archive.by_index(index).unwrap();
            let name = file.name().unwrap().into_owned();
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes).unwrap();
            (name, bytes)
        })
        .collect()
}

fn replace_part(parts: &mut BTreeMap<String, Vec<u8>>, name: &str, closing: &str, insert: &str) {
    let source = String::from_utf8(parts.remove(name).unwrap()).unwrap();
    assert!(source.contains(closing));
    parts.insert(
        name.to_owned(),
        source
            .replace(closing, &format!("{insert}{closing}"))
            .into_bytes(),
    );
}

fn template(path: &Path) {
    let mut document = Document::new();
    let mut parts = archive_parts(document.to_bytes().unwrap());
    let xml = format!(
        r#"<w:document xmlns:w="{WORD}" xmlns:r="{OFFICE_REL}"><w:body>
      <w:p><w:r><w:t>Титульный лист</w:t></w:r></w:p>
      <w:p><w:r><w:t>{{{{body}}}}</w:t></w:r></w:p>
      <w:p><w:r><w:rPr><w:b/></w:rPr><w:t xml:space="preserve">Работа {{{{те</w:t></w:r><w:r><w:t>ма}}}}, вариант {{{{вариант}}}}.</w:t></w:r></w:p>
      <w:sectPr><w:headerReference w:type="default" r:id="rId91"/><w:footerReference w:type="default" r:id="rId92"/><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1134" w:right="850" w:bottom="1134" w:left="1701" w:header="708" w:footer="708" w:gutter="0"/></w:sectPr>
    </w:body></w:document>"#
    );
    parts.insert("word/document.xml".into(), xml.into_bytes());
    for (number, name, kind, value) in [
        (91, "header", "hdr", "Номер {{вариант}}"),
        (92, "footer", "ftr", "Тема {{тема}}"),
    ] {
        let part = format!("word/{name}1.xml");
        replace_part(
            &mut parts,
            "word/_rels/document.xml.rels",
            "</Relationships>",
            &format!(
                r#"<Relationship Id="rId{number}" Type="{OFFICE_REL}/{name}" Target="{name}1.xml"/>"#
            ),
        );
        replace_part(
            &mut parts,
            "[Content_Types].xml",
            "</Types>",
            &format!(
                r#"<Override PartName="/{part}" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.{name}+xml"/>"#
            ),
        );
        parts.insert(
            part,
            format!(
                r#"<w:{kind} xmlns:w="{WORD}"><w:p><w:r><w:t>{value}</w:t></w:r></w:p></w:{kind}>"#
            )
            .into_bytes(),
        );
    }
    write_archive(path, &parts);
}

fn write_archive(path: &Path, parts: &BTreeMap<String, Vec<u8>>) {
    let mut out = ZipWriter::new(fs::File::create(path).unwrap());
    for (name, bytes) in parts {
        out.start_file(name, SimpleFileOptions::default()).unwrap();
        out.write_all(bytes).unwrap();
    }
    out.finish().unwrap();
}

fn part<'a>(parts: &'a BTreeMap<String, Vec<u8>>, name: &str) -> &'a str {
    std::str::from_utf8(&parts[name]).unwrap()
}

fn check_metadata(parts: &BTreeMap<String, Vec<u8>>) {
    let core = roxmltree::Document::parse(part(parts, "docProps/core.xml")).unwrap();
    let value = |name| {
        core.root_element()
            .children()
            .find(|node| node.has_tag_name(name))
            .unwrap()
            .text()
            .unwrap()
    };
    assert_eq!(value("creator"), "fast-docx-test");
    assert_eq!(value("lastModifiedBy"), "fast-docx-test");
    assert_eq!(value("revision"), "1");
    assert_eq!(value("created"), value("modified"));
    let time = chrono::DateTime::parse_from_rfc3339(value("created")).unwrap();
    assert!(chrono::Utc::now().timestamp().abs_diff(time.timestamp()) < 60);
    let app = part(parts, "docProps/app.xml");
    assert!(app.contains("Microsoft® Word LTSC"));
    assert!(app.contains("16.0000"));
}

#[test]
fn create_fill_inspect_patch() {
    let directory = tempdir().unwrap();
    let path = directory.path();
    template(&path.join("шаблон.docx"));
    fs::write(path.join("report.md"), "\u{feff}# Вывод — результаты\n\nТекст для проверки.\n\n| Параметр | Значение |\n| --- | --- |\n| Сигнал | 21 |\n\n![Схема](figure.png)\n").unwrap();
    let png: [u8; 68] = [
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 4,
        0, 0, 0, 181, 28, 12, 2, 0, 0, 0, 11, 73, 68, 65, 84, 120, 218, 99, 252, 255, 31, 0, 3, 3,
        2, 0, 239, 163, 55, 91, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];
    fs::write(path.join("image.png"), png).unwrap();
    fs::write(path.join("images.json"), br#"{"figure.png":"image.png"}"#).unwrap();
    fs::write(
        path.join("values.json"),
        "\u{feff}{\"тема\":\"сигнал И & С — замер\",\"вариант\":\"21\"}",
    )
    .unwrap();

    successful(
        path,
        &[
            "create",
            "report.md",
            "draft.docx",
            "--template",
            "шаблон.docx",
            "--insert-body",
            "--images",
            "images.json",
        ],
    );
    assert!(successful(path, &["inspect", "draft.docx"]).contains("Вывод – результаты"));
    successful(
        path,
        &["fill", "draft.docx", "filled.docx", "--json", "values.json"],
    );
    let filled = archive_parts(fs::read(path.join("filled.docx")).unwrap());
    check_metadata(&filled);
    let document = part(&filled, "word/document.xml");
    let parsed = roxmltree::Document::parse(document).unwrap();
    assert_eq!(
        parsed
            .descendants()
            .filter(|n| n.has_tag_name((WORD, "tbl")))
            .count(),
        1
    );
    assert_eq!(
        parsed
            .descendants()
            .filter(|n| n.has_tag_name((WORD, "drawing")))
            .count(),
        1
    );
    assert!(
        parsed
            .descendants()
            .any(|n| n.attribute((WORD, "left")) == Some("1701"))
    );
    assert!(parsed.descendants().any(|n| {
        n.has_tag_name((WORD, "t"))
            && n.text()
                .is_some_and(|text| text.contains("Работа сигнал И & С – замер"))
            && n.parent()
                .unwrap()
                .descendants()
                .any(|child| child.has_tag_name((WORD, "b")))
    }));
    assert!(part(&filled, "word/header1.xml").contains("Номер 21"));
    assert!(part(&filled, "word/footer1.xml").contains("Тема сигнал И &amp; С – замер"));

    let results = successful(
        path,
        &[
            "inspect",
            "filled.docx",
            "--contains",
            "ТЕКСТ ДЛЯ",
            "--limit",
            "1",
        ],
    );
    let hit: Value = serde_json::from_str(results.trim()).unwrap();
    assert_eq!(hit["text"], "Текст для проверки.");
    fs::write(
        path.join("edits.json"),
        json!([
            {"id": hit["id"], "old": "Текст для", "new": "Новый текст & "},
            {"id": hit["id"], "old": " проверки.", "new": "<проверено>"}
        ])
        .to_string(),
    )
    .unwrap();
    successful(
        path,
        &["patch", "filled.docx", "final.docx", "--json", "edits.json"],
    );
    let final_parts = archive_parts(fs::read(path.join("final.docx")).unwrap());
    assert_eq!(
        filled.keys().collect::<Vec<_>>(),
        final_parts.keys().collect::<Vec<_>>()
    );
    let changed: Vec<_> = filled
        .keys()
        .filter(|name| filled[*name] != final_parts[*name])
        .collect();
    assert_eq!(changed, ["word/document.xml"]);
    let results = successful(path, &["inspect", "final.docx", "--limit", "0"]);
    assert!(
        results
            .lines()
            .any(|line| serde_json::from_str::<Value>(line).unwrap()["text"]
                == "Новый текст & <проверено>")
    );
    assert!(results.lines().next().unwrap().contains("Титульный лист"));
    assert!(
        !cli(
            path,
            &["patch", "final.docx", "failed.docx", "--json", "edits.json"]
        )
        .status
        .success()
    );
    assert!(!path.join("failed.docx").exists());
    assert!(
        !cli(
            path,
            &["patch", "filled.docx", "final.docx", "--json", "edits.json"]
        )
        .status
        .success()
    );
    assert_eq!(
        archive_parts(fs::read(path.join("final.docx")).unwrap()),
        final_parts
    );

    successful(
        path,
        &[
            "create",
            "report.md",
            "styled.docx",
            "--no-normalize-dashes",
            "--template",
            "шаблон.docx",
            "--images",
            "images.json",
        ],
    );
    let styled = successful(path, &["inspect", "styled.docx"]);
    assert!(!styled.contains("Титульный лист"));
    assert!(styled.contains("Вывод — результаты"));
}

#[test]
fn patch_normalizes_dashes_after_edits_and_preserves_formatting() {
    let directory = tempdir().unwrap();
    let path = directory.path();
    let source = path.join("отчёт.docx");
    template(&source);
    let mut parts = archive_parts(fs::read(&source).unwrap());
    let body = concat!(
        r#"<w:p><w:r><w:rPr><w:b/></w:rPr><w:t xml:space="preserve">Сигнал — шум — </w:t></w:r>"#,
        r#"<w:hyperlink w:anchor="—"><w:r><w:t>а&#08212;б&#x002014;в – - -- −</w:t></w:r></w:hyperlink>"#,
        r#"<w:r><w:t>—<!-- — -->&amp;#8212;<![CDATA[ — &#8212; ]]></w:t><w:instrText>—</w:instrText></w:r></w:p>"#,
        r#"<w:tbl><w:tr><w:tc><w:p><w:r><w:t>Таблица — текст</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#,
        r#"<w:p><w:r><w:pict><v:shape xmlns:v="urn:schemas-microsoft-com:vml"><v:textbox><w:txbxContent>"#,
        r#"<w:p><w:r><w:t>Надпись — текст</w:t></w:r></w:p></w:txbxContent></v:textbox></v:shape></w:pict></w:r></w:p>"#,
    );
    replace_part(&mut parts, "word/document.xml", "<w:sectPr>", body);
    let original = part(&parts, "word/document.xml").replace("Титульный лист", "Титульный — лист");
    parts.insert("word/document.xml".into(), original.as_bytes().to_vec());
    let mut expected = parts.clone();
    let updated_body = body
        .replace("Сигнал — шум —", "Сигнал – шум –")
        .replace("а&#08212;б&#x002014;в", "а–б–в")
        .replace("<w:t>—", "<w:t>–")
        .replace("<![CDATA[ —", "<![CDATA[ –")
        .replace("Таблица — текст", "Таблица – текст")
        .replace("Надпись — текст", "Надпись – текст");
    let updated = original
        .replace(body, &updated_body)
        .replace("Титульный — лист", "Титульный – отчёт");
    expected.insert("word/document.xml".into(), updated.into_bytes());

    for (name, root) in [
        ("header1", "hdr"),
        ("footer1", "ftr"),
        ("footnotes", "footnotes"),
        ("endnotes", "endnotes"),
        ("comments", "comments"),
    ] {
        let part = format!("word/{name}.xml");
        if !parts.contains_key(&part) {
            replace_part(
                &mut parts,
                "[Content_Types].xml",
                "</Types>",
                &format!(
                    r#"<Override PartName="/{part}" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.{name}+xml"/>"#
                ),
            );
        }
        let xml = format!(
            r#"<w:{root} xmlns:w="{WORD}"><w:p><w:r><w:t>{name} — текст</w:t></w:r></w:p></w:{root}>"#
        );
        parts.insert(part.clone(), xml.as_bytes().to_vec());
        expected.insert(part, xml.replace('—', "–").into_bytes());
    }
    expected.insert(
        "[Content_Types].xml".into(),
        parts["[Content_Types].xml"].clone(),
    );
    parts.insert(
        "customXml/example.xml".into(),
        "<text>—</text>".as_bytes().to_vec(),
    );
    expected.insert(
        "customXml/example.xml".into(),
        parts["customXml/example.xml"].clone(),
    );
    write_archive(&source, &parts);
    fs::write(
        path.join("edits.json"),
        json!([{"id": "p1", "old": "Титульный — лист", "new": "Титульный — отчёт"}]).to_string(),
    )
    .unwrap();

    successful(
        path,
        &["patch", "отчёт.docx", "копия.docx", "--json", "edits.json"],
    );
    assert_eq!(
        archive_parts(fs::read(path.join("копия.docx")).unwrap()),
        expected
    );
    assert_eq!(archive_parts(fs::read(&source).unwrap()), parts);

    successful(
        path,
        &[
            "patch",
            "отчёт.docx",
            "длинные.docx",
            "--json",
            "edits.json",
            "--no-normalize-dashes",
        ],
    );
    let preserved = archive_parts(fs::read(path.join("длинные.docx")).unwrap());
    let edited = original.replace("Титульный — лист", "Титульный — отчёт");
    parts.insert("word/document.xml".into(), edited.into_bytes());
    assert_eq!(preserved, parts);
}
