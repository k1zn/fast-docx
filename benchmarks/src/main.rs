#![forbid(unsafe_code)]

use std::hint::black_box;
use std::io::{Cursor, Read};
use std::sync::Arc;
use std::time::Instant;

use docx_rs::{
    DocumentChild, Docx, Paragraph, Run, Table, TableCell, TableCellContent, TableChild, TableRow,
    TableRowChild,
};
use office_oxide::docx::write::DocxWriter;
use office_oxide::{create::create_from_markdown_to_writer, format::DocumentFormat};

const WORD: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

struct Report {
    paragraphs: Vec<String>,
    rows: Vec<Vec<String>>,
}

impl Report {
    fn new(paragraphs: usize, rows: usize) -> Self {
        let paragraphs = (0..paragraphs)
            .map(|i| format!("Абзац {i}. Обработка сигнала датчика."))
            .collect();
        let mut table = vec![
            ["Номер", "Параметр", "Значение", "Единица", "Состояние"]
                .map(str::to_owned)
                .to_vec(),
        ];
        table.extend((1..=rows).map(|i| {
            vec![
                i.to_string(),
                "Амплитуда".into(),
                (i * 3).to_string(),
                "мВ".into(),
                "Измерено".into(),
            ]
        }));
        Self {
            paragraphs,
            rows: table,
        }
    }

    fn markdown(&self) -> String {
        let mut markdown = format!("{}\n\n", self.paragraphs.join("\n\n"));
        for (index, row) in self.rows.iter().enumerate() {
            markdown.push_str(&format!("| {} |\n", row.join(" | ")));
            if index == 0 {
                markdown.push_str("| --- | --- | --- | --- | --- |\n");
            }
        }
        markdown
    }

    fn expected(&self) -> Vec<&str> {
        self.paragraphs
            .iter()
            .chain(self.rows.iter().flatten())
            .map(String::as_str)
            .collect()
    }
}

fn rdocx_table(report: &Report) -> Vec<u8> {
    let mut document = rdocx::Document::new();
    for text in &report.paragraphs {
        document.add_paragraph(text);
    }
    let mut table = document.add_table(report.rows.len(), 5);
    for (row, cells) in report.rows.iter().enumerate() {
        for (col, value) in cells.iter().enumerate() {
            table.cell(row, col).unwrap().set_text(value);
        }
    }
    document.to_bytes().unwrap()
}

fn oxide_table(report: &Report) -> Vec<u8> {
    let mut doc = DocxWriter::new();
    for text in &report.paragraphs {
        doc.add_paragraph(text);
    }
    let rows: Vec<Vec<&str>> = report
        .rows
        .iter()
        .map(|cells| cells.iter().map(String::as_str).collect())
        .collect();
    doc.add_table(&rows);
    let mut output = Cursor::new(Vec::new());
    doc.write_to(&mut output).unwrap();
    output.into_inner()
}

fn docx_rs_table(report: &Report) -> Vec<u8> {
    let paragraph = |text: &str| Paragraph::new().add_run(Run::new().add_text(text));
    let mut doc = Docx::new();
    for text in &report.paragraphs {
        doc = doc.add_paragraph(paragraph(text));
    }
    let rows = report
        .rows
        .iter()
        .map(|cells| {
            TableRow::new(
                cells
                    .iter()
                    .map(|text| TableCell::new().add_paragraph(paragraph(text)))
                    .collect(),
            )
        })
        .collect();
    let mut output = Cursor::new(Vec::new());
    doc.add_table(Table::new(rows))
        .build()
        .pack(&mut output)
        .unwrap();
    output.into_inner()
}

fn rdocx_markdown(markdown: &str) -> Vec<u8> {
    let mut result = rdocx::Document::from_markdown(markdown).unwrap();
    assert!(result.diagnostics.is_empty());
    result.document.to_bytes().unwrap()
}

fn oxide_markdown(markdown: &str) -> Vec<u8> {
    let mut output = Cursor::new(Vec::new());
    create_from_markdown_to_writer(markdown, DocumentFormat::Docx, &mut output).unwrap();
    output.into_inner()
}

fn check(bytes: &[u8], report: &Report) {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut body = String::new();
    archive
        .by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut body)
        .unwrap();
    let xml = roxmltree::Document::parse(&body).unwrap();
    let text: Vec<_> = xml
        .descendants()
        .filter(|node| node.has_tag_name((WORD, "t")))
        .filter_map(|node| node.text().filter(|text| !text.is_empty()))
        .collect();
    assert_eq!(text, report.expected());
    let table = xml
        .descendants()
        .find(|node| node.has_tag_name((WORD, "tbl")))
        .unwrap();
    let rows: Vec<_> = table
        .children()
        .filter(|node| node.has_tag_name((WORD, "tr")))
        .collect();
    assert_eq!(rows.len(), report.rows.len());
    assert!(rows.iter().all(|row| {
        row.children()
            .filter(|node| node.has_tag_name((WORD, "tc")))
            .count()
            == 5
    }));
}

fn docx_rs_text(bytes: &[u8]) -> String {
    let document = docx_rs::read_docx(bytes).unwrap();
    let mut text = String::new();
    for child in document.document.children {
        match child {
            DocumentChild::Paragraph(paragraph) => text.push_str(&paragraph.raw_text()),
            DocumentChild::Table(table) => {
                for TableChild::TableRow(row) in table.rows {
                    for TableRowChild::TableCell(cell) in row.cells {
                        for item in cell.children {
                            if let TableCellContent::Paragraph(paragraph) = item {
                                text.push_str(&paragraph.raw_text());
                            }
                        }
                    }
                }
            }
            _ => (),
        }
    }
    text
}

fn measure<T>(operation: impl Fn() -> T) -> f64 {
    black_box(operation());
    let mut times: Vec<_> = (0..7)
        .map(|_| {
            let start = Instant::now();
            let output = black_box(operation());
            let elapsed = start.elapsed().as_secs_f64() * 1000.0;
            drop(output);
            elapsed
        })
        .collect();
    times.sort_by(f64::total_cmp);
    times[times.len() / 2]
}

fn write_report(report: &Report, label: &str) -> Arc<[u8]> {
    let markdown = report.markdown();
    let direct = [
        ("rdocx", rdocx_table as fn(&Report) -> Vec<u8>),
        ("docx-rs", docx_rs_table),
        ("office_oxide", oxide_table),
    ];
    let markdown_writers = [
        ("rdocx", rdocx_markdown as fn(&str) -> Vec<u8>),
        ("office_oxide", oxide_markdown),
    ];
    println!("{label}");
    for (name, writer) in direct {
        check(&writer(report), report);
        println!(
            "  structured to DOCX / {name:13} {:8.2} ms",
            measure(|| writer(black_box(report)))
        );
    }
    for (name, writer) in markdown_writers {
        check(&writer(&markdown), report);
        println!(
            "  Markdown to DOCX   / {name:13} {:8.2} ms",
            measure(|| writer(black_box(&markdown)))
        );
    }
    rdocx_markdown(&markdown).into()
}

fn read_report(bytes: Arc<[u8]>) {
    let rust_docx = || rust_docx::parse_document_blocks(&bytes).unwrap();
    let oxide = || {
        office_oxide::Document::from_reader(Cursor::new(bytes.clone()), DocumentFormat::Docx)
            .unwrap()
            .plain_text()
    };
    let rdocx = || rdocx::Document::from_bytes(&bytes).unwrap().text();
    let docx_rs = || docx_rs_text(&bytes);
    for text in [oxide(), rdocx(), docx_rs()] {
        assert!(text.contains("Обработка сигнала датчика") && text.contains("Измерено"));
    }
    assert!(
        rust_docx()
            .blocks
            .iter()
            .any(|block| block.content.contains("Обработка сигнала датчика"))
    );
    println!(
        "  DOCX extraction    / {:13} {:8.2} ms",
        "rdocx",
        measure(rdocx)
    );
    println!(
        "  DOCX extraction    / {:13} {:8.2} ms",
        "docx-rs",
        measure(docx_rs)
    );
    println!(
        "  DOCX extraction    / {:13} {:8.2} ms",
        "office_oxide",
        measure(oxide)
    );
    println!(
        "  DOCX blocks        / {:13} {:8.2} ms",
        "rust-docx",
        measure(rust_docx)
    );
}

fn main() {
    read_report(write_report(
        &Report::new(30, 25),
        "30 paragraphs, table 25x5",
    ));
    read_report(write_report(
        &Report::new(100, 600),
        "100 paragraphs, table 600x5",
    ));
}
