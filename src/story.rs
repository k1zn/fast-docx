use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::sync::LazyLock;

use anyhow::{Context, Result, bail, ensure};
use regex::Regex;
use roxmltree::{Document, Node, NodeId};

use crate::xml::{WORD, replace_run_text, splice, word};

static SLOT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{\{([\p{L}\p{N}_.-]+)\}\}").unwrap());

pub struct Story<'a, 'input: 'a> {
    root: Node<'a, 'input>,
    edits: HashMap<NodeId, String>,
}

struct Runs<'a, 'input: 'a> {
    nodes: Vec<Node<'a, 'input>>,
    starts: Vec<usize>,
    text: String,
}

impl<'a, 'input: 'a> Story<'a, 'input> {
    pub fn new(root: Node<'a, 'input>) -> Self {
        Self {
            root,
            edits: HashMap::new(),
        }
    }

    pub fn main(xml: &'a Document<'input>) -> Result<Self> {
        let body = xml
            .root_element()
            .children()
            .find(|node| word(*node, "body"));
        Ok(Self::new(body.context(
            "Expected a DOCX with a WordprocessingML main body",
        )?))
    }

    pub fn paragraphs(&self) -> impl Iterator<Item = Node<'a, 'input>> + use<'a, 'input> {
        self.root.descendants().filter(|node| word(*node, "p"))
    }

    pub fn validate_body_marker(&self) -> Result<()> {
        let mut candidates = self
            .root
            .children()
            .filter(Node::is_element)
            .filter(|node| word(*node, "p") && self.visible_text(*node) == "{{body}}");
        let marker = candidates.next();
        let Some(paragraph) = marker.filter(|_| candidates.next().is_none()) else {
            bail!("Template requires one standalone {{{{body}}}} paragraph");
        };
        for child in paragraph.children().filter(Node::is_element) {
            if word(child, "pPr") {
                ensure!(
                    !child.children().any(|node| word(node, "sectPr")),
                    "The {{{{body}}}} paragraph cannot contain a section break"
                );
            } else {
                ensure!(
                    word(child, "r")
                        && child
                            .children()
                            .filter(Node::is_element)
                            .all(|node| word(node, "rPr") || word(node, "t")),
                    "The {{{{body}}}} paragraph must contain ordinary text runs"
                );
            }
        }
        Ok(())
    }

    fn text_at(&self, node: Node<'a, 'input>) -> &str {
        self.edits
            .get(&node.id())
            .map(String::as_str)
            .or_else(|| node.text())
            .unwrap_or_default()
    }

    pub fn visible_text(&self, paragraph: Node<'a, 'input>) -> String {
        let mut text = String::new();
        for node in paragraph.descendants() {
            let name = node.tag_name();
            if name.namespace() != Some(WORD) || !matches!(name.name(), "t" | "tab" | "br" | "cr") {
                continue;
            }
            if node
                .ancestors()
                .skip(1)
                .find(|ancestor| word(*ancestor, "p"))
                != Some(paragraph)
            {
                continue;
            }
            match name.name() {
                "t" => text.push_str(self.text_at(node)),
                "tab" => text.push('\t'),
                _ => text.push('\n'),
            }
        }
        text
    }

    fn editable_groups(&self, paragraph: Node<'a, 'input>) -> Vec<Runs<'a, 'input>> {
        if paragraph.descendants().any(|node| {
            ["fldChar", "fldSimple", "instrText"]
                .iter()
                .any(|name| word(node, name))
        }) || paragraph.ancestors().skip(1).any(|node| {
            ["ins", "del", "moveTo", "moveFrom"]
                .iter()
                .any(|name| word(node, name))
        }) {
            return Vec::new();
        }
        let mut groups = Vec::new();
        let mut current = Runs {
            nodes: Vec::new(),
            starts: Vec::new(),
            text: String::new(),
        };
        let finish = |groups: &mut Vec<_>, current: &mut Runs<'a, 'input>| {
            if !current.nodes.is_empty() {
                groups.push(Runs {
                    nodes: std::mem::take(&mut current.nodes),
                    starts: std::mem::take(&mut current.starts),
                    text: std::mem::take(&mut current.text),
                });
            }
        };
        for run in paragraph.children().filter(Node::is_element) {
            if word(run, "pPr") {
                continue;
            }
            if !word(run, "r") {
                finish(&mut groups, &mut current);
                continue;
            }
            for child in run.children().filter(Node::is_element) {
                if word(child, "rPr") {
                    continue;
                }
                if word(child, "t") && child.children().all(|node| node.is_text()) {
                    let text = self.text_at(child);
                    if !text.is_empty() {
                        current.starts.push(current.text.len());
                        current.nodes.push(child);
                        current.text.push_str(text);
                    }
                } else {
                    finish(&mut groups, &mut current);
                }
            }
        }
        finish(&mut groups, &mut current);
        groups
    }

    fn replace(&mut self, group: &Runs<'a, 'input>, matches: Vec<(Range<usize>, &str)>) {
        for (range, replacement) in matches.into_iter().rev() {
            let first = group.starts.partition_point(|start| *start <= range.start) - 1;
            let last = group.starts.partition_point(|start| *start < range.end) - 1;
            let left = group.nodes[first];
            let right = group.nodes[last];
            let before = &self.text_at(left)[..range.start - group.starts[first]];
            let after = &self.text_at(right)[range.end - group.starts[last]..];
            if first == last {
                self.edits
                    .insert(left.id(), format!("{before}{replacement}{after}"));
            } else {
                let keep_right = after.to_owned();
                self.edits
                    .insert(left.id(), format!("{before}{replacement}"));
                for node in &group.nodes[first + 1..last] {
                    self.edits.insert(node.id(), String::new());
                }
                self.edits.insert(right.id(), keep_right);
            }
        }
    }

    pub fn patch(&mut self, paragraph: Node<'a, 'input>, old: &str, new: &str) -> Result<()> {
        let text = self.visible_text(paragraph);
        let first = text.find(old);
        let message = "expected one occurrence of old text in editable runs";
        ensure!(
            !old.is_empty() && first.is_some() && first == text.rfind(old),
            "{message}"
        );
        let target = self
            .editable_groups(paragraph)
            .into_iter()
            .find_map(|group| group.text.find(old).map(|start| (group, start)));
        let (group, start) = target.context(message)?;
        self.replace(&group, vec![(start..start + old.len(), new)]);
        Ok(())
    }

    pub fn fill(
        &mut self,
        values: &BTreeMap<String, String>,
        found: &mut HashMap<String, usize>,
    ) -> Result<()> {
        for paragraph in self.paragraphs() {
            let text = self.visible_text(paragraph);
            let mut tokens = HashMap::new();
            for capture in SLOT.captures_iter(&text) {
                let key = capture.get(1).unwrap().as_str();
                *tokens.entry(key).or_insert(0) += 1;
            }
            if tokens.is_empty() {
                continue;
            }
            let groups = self.editable_groups(paragraph);
            let mut editable = HashMap::new();
            for group in &groups {
                let mut replacements = Vec::new();
                for capture in SLOT.captures_iter(&group.text) {
                    let key = capture.get(1).unwrap().as_str();
                    *editable.entry(key).or_insert(0) += 1;
                    if let Some(value) = values.get(key) {
                        replacements.push((capture.get(0).unwrap().range(), value.as_str()));
                    }
                }
                self.replace(group, replacements);
            }
            ensure!(
                tokens == editable,
                "template fields must be in ordinary Word text runs"
            );
            for (key, count) in tokens {
                *found.entry(key.to_owned()).or_default() += count;
            }
        }
        Ok(())
    }

    pub fn render(self, source: &str) -> Option<String> {
        if self.edits.is_empty() {
            return None;
        }
        let document = self.root.document();
        let changes = self
            .edits
            .into_iter()
            .map(|(id, text)| replace_run_text(source, document.get_node(id).unwrap(), &text))
            .collect();
        Some(splice(source, changes))
    }
}
