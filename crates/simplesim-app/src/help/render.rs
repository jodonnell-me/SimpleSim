//! A small Markdown reader for the help pages, and the code that draws what it reads.
//!
//! The pages use a few kinds of text only: `#` and `##` headings, paragraphs, `-` lists,
//! numbered `1.` lists, `**bold**`, `` `code` `` and links `[text](page-id)`. An image `![alt](x)` shows its alt
//! text. Anything else is kept as plain text, so no word of a page is ever lost.

use egui::{RichText, Ui};

/// A piece of text inside a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Span {
    /// Plain text.
    Text(String),
    /// Bold text.
    Bold(String),
    /// Code, such as a file name or a key.
    Code(String),
    /// A link that opens another help page.
    Link {
        /// What the reader sees.
        text: String,
        /// The id of the page it opens.
        target: String,
    },
}

/// A block of a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// A heading. `level` is 1 for `#` and 2 for `##`.
    Heading {
        /// 1 or 2.
        level: u8,
        /// The heading text.
        spans: Vec<Span>,
    },
    /// A paragraph (its lines are joined with one space).
    Paragraph(Vec<Span>),
    /// A bulleted list; one entry per `-` line.
    List(Vec<Vec<Span>>),
    /// A numbered list; one entry per `1.`, `2.`, … line.
    Numbered(Vec<Vec<Span>>),
}

/// Reads the text of a page into blocks.
pub fn parse(source: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut paragraph: Vec<&str> = Vec::new();
    let mut list: Vec<String> = Vec::new();

    fn flush_paragraph(blocks: &mut Vec<Block>, paragraph: &mut Vec<&str>) {
        if !paragraph.is_empty() {
            blocks.push(Block::Paragraph(parse_inline(&paragraph.join(" "))));
            paragraph.clear();
        }
    }
    fn flush_list(blocks: &mut Vec<Block>, list: &mut Vec<String>, numbered: bool) {
        if !list.is_empty() {
            let items = list.iter().map(|t| parse_inline(t)).collect();
            blocks.push(if numbered {
                Block::Numbered(items)
            } else {
                Block::List(items)
            });
            list.clear();
        }
    }
    // Whether the list being read is a numbered one.
    let mut numbered = false;

    for raw in source.lines() {
        let line = raw.trim_end();
        let trimmed = line.trim_start();
        if trimmed.is_empty() {
            flush_paragraph(&mut blocks, &mut paragraph);
            flush_list(&mut blocks, &mut list, numbered);
        } else if let Some(text) = trimmed.strip_prefix("## ") {
            flush_paragraph(&mut blocks, &mut paragraph);
            flush_list(&mut blocks, &mut list, numbered);
            blocks.push(Block::Heading {
                level: 2,
                spans: parse_inline(text.trim()),
            });
        } else if let Some(text) = trimmed.strip_prefix("# ") {
            flush_paragraph(&mut blocks, &mut paragraph);
            flush_list(&mut blocks, &mut list, numbered);
            blocks.push(Block::Heading {
                level: 1,
                spans: parse_inline(text.trim()),
            });
        } else if let Some(text) = trimmed.strip_prefix("- ") {
            flush_paragraph(&mut blocks, &mut paragraph);
            if numbered {
                flush_list(&mut blocks, &mut list, numbered);
                numbered = false;
            }
            list.push(text.trim().to_owned());
        } else if let Some(text) = numbered_item(trimmed, if numbered { list.len() + 1 } else { 1 })
        {
            flush_paragraph(&mut blocks, &mut paragraph);
            if !numbered {
                flush_list(&mut blocks, &mut list, numbered);
                numbered = true;
            }
            list.push(text.trim().to_owned());
        } else if !list.is_empty() && line.starts_with(' ') {
            // A wrapped list line belongs to the entry above it.
            if let Some(last) = list.last_mut() {
                last.push(' ');
                last.push_str(trimmed);
            }
        } else {
            flush_list(&mut blocks, &mut list, numbered);
            paragraph.push(trimmed);
        }
    }
    flush_paragraph(&mut blocks, &mut paragraph);
    flush_list(&mut blocks, &mut list, numbered);
    blocks
}

/// The words after the number, when `line` is item `number` of a numbered list: "2. Words".
/// Any other number starts a list only at 1, so that a sentence that begins with a number
/// stays a sentence.
fn numbered_item(line: &str, number: usize) -> Option<&str> {
    let after = |n: usize| line.strip_prefix(&format!("{n}. "));
    after(number).or_else(|| after(1))
}

/// Reads the bold text, code and links inside one line. Marks that are not closed stay
/// in the text as they are.
pub fn parse_inline(line: &str) -> Vec<Span> {
    let mut spans = Vec::new();
    let mut text = String::new();
    let mut rest = line;

    fn push_text(spans: &mut Vec<Span>, text: &mut String) {
        if !text.is_empty() {
            spans.push(Span::Text(std::mem::take(text)));
        }
    }

    while let Some(c) = rest.chars().next() {
        if let Some(inner) = rest.strip_prefix("**")
            && let Some(end) = inner.find("**")
            && end > 0
        {
            push_text(&mut spans, &mut text);
            spans.push(Span::Bold(inner[..end].to_owned()));
            rest = &inner[end + 2..];
            continue;
        }
        if let Some(inner) = rest.strip_prefix('`')
            && let Some(end) = inner.find('`')
            && end > 0
        {
            push_text(&mut spans, &mut text);
            spans.push(Span::Code(inner[..end].to_owned()));
            rest = &inner[end + 1..];
            continue;
        }
        let (is_image, link_start) = match rest.strip_prefix("![") {
            Some(after) => (true, after),
            None => (false, rest.strip_prefix('[').unwrap_or("")),
        };
        if (is_image || rest.starts_with('['))
            && let Some(close) = link_start.find("](")
            && !link_start[..close].contains('[')
        {
            let after = &link_start[close + 2..];
            if let Some(end) = after.find(')')
                && !after[..end].contains('(')
            {
                let label = link_start[..close].to_owned();
                let target = after[..end].trim().to_owned();
                push_text(&mut spans, &mut text);
                if is_image || target.is_empty() || target.contains([' ', '/', ':', '.']) {
                    // Not a page link: show the words only.
                    spans.push(Span::Text(label));
                } else {
                    spans.push(Span::Link {
                        text: label,
                        target,
                    });
                }
                rest = &after[end + 1..];
                continue;
            }
        }
        text.push(c);
        rest = &rest[c.len_utf8()..];
    }
    push_text(&mut spans, &mut text);
    spans
}

/// The words of some spans, without any marks.
pub fn plain(spans: &[Span]) -> String {
    spans
        .iter()
        .map(|s| match s {
            Span::Text(t) | Span::Bold(t) | Span::Code(t) => t.as_str(),
            Span::Link { text, .. } => text.as_str(),
        })
        .collect()
}

/// Every page id that the links in `blocks` point to.
pub fn link_targets(blocks: &[Block]) -> Vec<String> {
    fn of(spans: &[Span], out: &mut Vec<String>) {
        for s in spans {
            if let Span::Link { target, .. } = s {
                out.push(target.clone());
            }
        }
    }
    let mut out = Vec::new();
    for block in blocks {
        match block {
            Block::Heading { spans, .. } | Block::Paragraph(spans) => of(spans, &mut out),
            Block::List(items) | Block::Numbered(items) => {
                items.iter().for_each(|i| of(i, &mut out))
            }
        }
    }
    out
}

/// Draws a page. Returns the id of the page a link opened, if one was clicked.
pub fn draw(ui: &mut Ui, blocks: &[Block]) -> Option<String> {
    let mut opened = None;
    for block in blocks {
        match block {
            Block::Heading { level, spans } => {
                ui.add_space(if *level == 1 { 2.0 } else { 8.0 });
                let size = if *level == 1 { 22.0 } else { 16.0 };
                ui.label(RichText::new(plain(spans)).strong().size(size));
                ui.add_space(2.0);
            }
            Block::Paragraph(spans) => {
                spans_wrapped(ui, spans, &mut opened);
                ui.add_space(6.0);
            }
            Block::List(items) => {
                for item in items {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.label("\u{2022}  ");
                        spans_inline(ui, item, &mut opened);
                    });
                }
                ui.add_space(6.0);
            }
            Block::Numbered(items) => {
                for (number, item) in (1..).zip(items) {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.label(format!("{number}. "));
                        spans_inline(ui, item, &mut opened);
                    });
                }
                ui.add_space(6.0);
            }
        }
    }
    opened
}

fn spans_wrapped(ui: &mut Ui, spans: &[Span], opened: &mut Option<String>) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        spans_inline(ui, spans, opened);
    });
}

fn spans_inline(ui: &mut Ui, spans: &[Span], opened: &mut Option<String>) {
    for span in spans {
        match span {
            Span::Text(t) => {
                ui.label(t);
            }
            Span::Bold(t) => {
                ui.label(RichText::new(t).strong());
            }
            Span::Code(t) => {
                ui.label(RichText::new(t).monospace());
            }
            Span::Link { text, target } => {
                if ui
                    .link(text)
                    .on_hover_text(format!("Open the page \"{target}\""))
                    .clicked()
                {
                    *opened = Some(target.clone());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_paragraphs_and_lists() {
        let blocks = parse("# Title\n\nOne line\nsecond line.\n\n## Part\n\n- a\n- b\n");
        assert_eq!(
            blocks,
            vec![
                Block::Heading {
                    level: 1,
                    spans: vec![Span::Text("Title".into())]
                },
                Block::Paragraph(vec![Span::Text("One line second line.".into())]),
                Block::Heading {
                    level: 2,
                    spans: vec![Span::Text("Part".into())]
                },
                Block::List(vec![
                    vec![Span::Text("a".into())],
                    vec![Span::Text("b".into())]
                ]),
            ]
        );
    }

    #[test]
    fn numbered_steps_are_a_list_with_one_entry_each() {
        let blocks = parse("Steps.\n\n1. Click\n2. Type the\n   size.\n3. OK\n\n- a\n");
        let words = |t: &str| vec![Span::Text(t.into())];
        assert_eq!(
            blocks,
            vec![
                Block::Paragraph(words("Steps.")),
                Block::Numbered(vec![words("Click"), words("Type the size."), words("OK")]),
                Block::List(vec![words("a")]),
            ]
        );
    }

    #[test]
    fn bold_code_and_links() {
        let spans = parse_inline("Use **Run** or `F5`, see [Results](results).");
        assert_eq!(
            spans,
            vec![
                Span::Text("Use ".into()),
                Span::Bold("Run".into()),
                Span::Text(" or ".into()),
                Span::Code("F5".into()),
                Span::Text(", see ".into()),
                Span::Link {
                    text: "Results".into(),
                    target: "results".into()
                },
                Span::Text(".".into()),
            ]
        );
    }

    #[test]
    fn unknown_syntax_stays_as_plain_text() {
        for text in [
            "**not closed",
            "`not closed",
            "[no target]",
            "[a](b",
            "### small heading",
            "2019. A year",
            "<b>html</b>",
            "*single*",
        ] {
            let blocks = parse(text);
            let words = match blocks.first() {
                Some(Block::Paragraph(s)) => plain(s),
                other => panic!("{text}: {other:?}"),
            };
            assert_eq!(words, text, "nothing may be lost");
        }
    }

    #[test]
    fn web_links_and_images_show_their_words_only() {
        let spans = parse_inline("![A picture](pic.png) and [site](https://example.org)");
        assert!(spans.iter().all(|s| matches!(s, Span::Text(_))));
        assert_eq!(plain(&spans), "A picture and site");
    }

    #[test]
    fn a_wrapped_list_line_joins_its_entry() {
        let blocks = parse("- first\n  continued\n- second\n");
        let Some(Block::List(items)) = blocks.first() else {
            panic!("a list");
        };
        assert_eq!(items.len(), 2);
        assert_eq!(plain(&items[0]), "first continued");
    }

    #[test]
    fn link_targets_are_collected_from_every_block() {
        let blocks = parse("# T\n\nSee [a](one).\n\n- and [b](two)\n");
        assert_eq!(link_targets(&blocks), vec!["one", "two"]);
    }

    #[test]
    fn non_ascii_text_is_kept() {
        let spans = parse_inline("Stress in MPa \u{2013} **von Mises** \u{3c3}");
        assert_eq!(plain(&spans), "Stress in MPa \u{2013} von Mises \u{3c3}");
    }
}
