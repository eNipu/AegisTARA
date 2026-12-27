//! What somebody wrote in a description, as blocks of the report.
//!
//! The app shows and edits descriptions as Markdown, so a report shows bold
//! text, lists and tables too, not their marks. A heading becomes a bold
//! line, because the headings of a report are its own. Nothing can be
//! clicked: the address of a link is printed behind its text, so nobody is
//! led somewhere they cannot see. A picture is only its description.

use weavon::ast::{Block as Node, Inline, Pandoc};

use super::doc::{Block, Look, Run, Style};
use crate::doc_import::plain_tables;

/// The text as blocks, one per line, so that line breaks survive. A line
/// without any formatting is a [`Block::Paragraph`]. Time O(text).
pub(crate) fn blocks(text: &str) -> Vec<Block> {
    let mut out = Vec::new();
    match read(text) {
        Some(doc) => add(&doc.blocks, Look::default(), &mut out),
        // Too deeply nested for the reader: then the text as it is.
        None => out.extend(text.lines().map(|line| normal(line.to_owned()))),
    }
    out
}

/// The text without formatting, for a cell of a spreadsheet.
pub(crate) fn plain(text: &str) -> String {
    lines(&blocks(text)).join("\n")
}

fn read(text: &str) -> Option<Pandoc> {
    let reader = weavon::formats::text_reader("gfm")?;
    let mut options = weavon::ReaderOptions::default();
    options.extensions = weavon::default_extensions("gfm");
    // "from $5 to $10" is about money, and `a:key:b` has no picture of a key.
    for off in [weavon::Extension::TexMathDollars, weavon::Extension::Emoji] {
        options.extensions.disable(off);
    }
    let mut doc = reader
        .read(
            &weavon::Sources::from_text(text),
            &options,
            &mut weavon::Context::pure(),
        )
        .ok()?;
    plain_tables(&mut doc);
    Some(doc)
}

fn normal(text: String) -> Block {
    Block::Paragraph(text, Style::Normal)
}

fn add(nodes: &[Node], look: Look, out: &mut Vec<Block>) {
    let list = |start, items: &[Vec<Node>]| Block::List {
        start,
        items: items
            .iter()
            .map(|item| {
                let mut inner = Vec::new();
                add(item, look, &mut inner);
                inner
            })
            .collect(),
    };
    let bold = Look { bold: true, ..look };
    for node in nodes {
        match node {
            Node::Plain(text) | Node::Para(text) => paragraphs(text, look, out),
            Node::Header(header) => paragraphs(&header.2, bold, out),
            Node::LineBlock(lines) => lines.iter().for_each(|l| paragraphs(l, look, out)),
            Node::CodeBlock(code) => out.push(Block::Preformatted(code.1.to_string())),
            Node::RawBlock(raw) => out.extend(raw.1.lines().map(|l| normal(l.to_owned()))),
            Node::BlockQuote(quote) => add(
                quote,
                Look {
                    italic: true,
                    ..look
                },
                out,
            ),
            Node::BulletList(items) => out.push(list(None, items)),
            Node::OrderedList(items) => out.push(list(
                Some(usize::try_from(items.0.start).unwrap_or(1)),
                &items.1,
            )),
            Node::DefinitionList(items) => {
                for (term, meanings) in items {
                    paragraphs(term, bold, out);
                    meanings.iter().for_each(|m| add(m, look, out));
                }
            }
            Node::Table(table) => {
                let bodies = table
                    .bodies
                    .iter()
                    .flat_map(|b| b.head.iter().chain(&b.body));
                let mut rows = (table.head.rows.iter())
                    .chain(bodies)
                    .chain(&table.foot.rows)
                    .map(|row| {
                        let cells = row.cells.iter().map(|cell| {
                            let mut inner = Vec::new();
                            add(&cell.content, look, &mut inner);
                            lines(&inner).join(" ")
                        });
                        cells.collect::<Vec<_>>()
                    });
                if let Some(headers) = rows.next() {
                    out.push(Block::Table {
                        headers,
                        rows: rows.collect(),
                    });
                }
            }
            Node::Figure(figure) => add(&figure.2, look, out),
            Node::Div(div) => add(&div.1, look, out),
            Node::HorizontalRule => {}
        }
    }
}

fn paragraphs(text: &[Inline], look: Look, out: &mut Vec<Block>) {
    let mut lines = vec![Vec::new()];
    inlines(text, look, &mut lines);
    for mut runs in lines {
        if runs.iter().all(|r| r.text.trim().is_empty()) {
            continue;
        }
        out.push(if runs.len() == 1 && runs[0].look == Look::default() {
            normal(runs.remove(0).text)
        } else {
            Block::Text(runs)
        });
    }
}

/// Adds `text` to the last of `lines`; a line break starts the next.
fn inlines(text: &[Inline], look: Look, lines: &mut Vec<Vec<Run>>) {
    fn say(text: &str, look: Look, lines: &mut [Vec<Run>]) {
        let Some(line) = lines.last_mut() else { return };
        match line.last_mut() {
            Some(run) if run.look == look => run.text.push_str(text),
            _ => line.push(Run {
                text: text.to_owned(),
                look,
            }),
        }
    }
    for inline in text {
        match inline {
            Inline::Str(s) => say(s, look, lines),
            Inline::Space => say(" ", look, lines),
            Inline::SoftBreak | Inline::LineBreak => lines.push(Vec::new()),
            Inline::Code(code) => say(&code.1, look, lines),
            Inline::Math(_, math) => say(math, look, lines),
            // HTML has no meaning in the app either; `<br>` is common in tables.
            Inline::RawInline(raw) if raw.1.starts_with("<br") => lines.push(Vec::new()),
            Inline::RawInline(raw) => say(&raw.1, look, lines),
            Inline::Emph(x) => inlines(
                x,
                Look {
                    italic: true,
                    ..look
                },
                lines,
            ),
            Inline::Strong(x) => inlines(x, Look { bold: true, ..look }, lines),
            Inline::Strikeout(x) => inlines(
                x,
                Look {
                    struck: true,
                    ..look
                },
                lines,
            ),
            Inline::Underline(x)
            | Inline::Superscript(x)
            | Inline::Subscript(x)
            | Inline::SmallCaps(x)
            | Inline::Quoted(_, x) => inlines(x, look, lines),
            Inline::Cite(cite) => inlines(&cite.1, look, lines),
            Inline::Span(span) => inlines(&span.1, look, lines),
            Inline::Image(image) => inlines(&image.1, look, lines),
            Inline::Note(note) => {
                let mut inner = Vec::new();
                add(note, look, &mut inner);
                say(
                    &format!(" ({})", self::lines(&inner).join(" ")),
                    look,
                    lines,
                );
            }
            Inline::Link(link) => {
                let (at, url) = (lines.len() - 1, &*link.2.url);
                let before = lines[at].iter().map(|r| r.text.len()).sum::<usize>();
                inlines(&link.1, look, lines);
                let label: String = lines[at].iter().map(|r| r.text.as_str()).collect();
                let label = label.get(before..).unwrap_or_default();
                // `#…` leads to a heading of the same text.
                let same = ["", "https://", "http://", "mailto:"]
                    .iter()
                    .any(|scheme| url.strip_prefix(scheme) == Some(label));
                if !url.starts_with('#') && !same {
                    say(&format!(" ({url})"), look, lines);
                }
            }
        }
    }
}

/// The lines of `blocks` without formatting; the items of a list keep their
/// mark.
fn lines(blocks: &[Block]) -> Vec<String> {
    let mut out = Vec::new();
    for block in blocks {
        match block {
            Block::Paragraph(text, _) | Block::Heading(_, text) => out.push(text.clone()),
            Block::Text(runs) => out.push(runs.iter().map(|r| r.text.as_str()).collect()),
            Block::Preformatted(text) => out.extend(text.lines().map(str::to_owned)),
            Block::List { start, items } => {
                for (i, item) in items.iter().enumerate() {
                    let mark = Block::mark(*start, i);
                    for (n, line) in lines(item).into_iter().enumerate() {
                        let mark = if n == 0 { mark.as_str() } else { "  " };
                        out.push(format!("{mark} {line}"));
                    }
                }
            }
            Block::Table { headers, rows } => {
                out.extend(std::iter::once(headers).chain(rows).map(|r| r.join(" | ")));
            }
            Block::Figure(_) | Block::Image(_) => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(text: &str) -> String {
        plain(text)
    }

    #[test]
    fn plain_text_stays_one_paragraph_per_line() {
        let text = "The CAN_RX_Buffer needs 5 V.\nFuses \"blown\" -- <key> a*b $x$ a:key:b www.a.example 出荷時";
        let lines = text.lines().map(|l| normal(l.to_owned()));
        assert_eq!(blocks(text), lines.collect::<Vec<_>>());
    }

    #[test]
    fn formatting_becomes_looks_lists_and_tables() {
        let text = "# Case\n**Bold *both*** ~~old~~\n\n3. one\n4. two\n   - deep\n\n\
                    | a | b |\n|---|---|\n| **1** | x<br>y |\n\n\
                    [Site](https://example.com/a) <https://b.example> [Case](#case)";
        let got = blocks(text);
        let look = |bold, italic, struck| Look {
            bold,
            italic,
            struck,
        };
        let run = |text: &str, look| Run {
            text: text.into(),
            look,
        };
        assert_eq!(
            got[0],
            Block::Text(vec![run("Case", look(true, false, false))])
        );
        assert_eq!(
            got[1],
            Block::Text(vec![
                run("Bold ", look(true, false, false)),
                run("both", look(true, true, false)),
                run(" ", Look::default()),
                run("old", look(false, false, true)),
            ])
        );
        let Block::List {
            start: Some(3),
            items,
        } = &got[2]
        else {
            panic!("{:?}", got[2]);
        };
        assert!(matches!(items[1][1], Block::List { start: None, .. }));
        assert_eq!(
            got[3],
            Block::Table {
                headers: vec!["a".into(), "b".into()],
                rows: vec![vec!["1".into(), "x y".into()]],
            }
        );
        assert_eq!(
            shown(text).lines().skip(2).collect::<Vec<_>>(),
            [
                "3. one",
                "4. two",
                "   • deep",
                "a | b",
                "1 | x y",
                "Site (https://example.com/a) https://b.example Case",
            ]
        );
    }

    #[test]
    fn deep_nesting_is_survived() {
        for mark in ["> ", "- ", "1. ", "**a ", "[", "![", "<b>"] {
            let text = mark.repeat(20_000) + "end";
            assert!(shown(&text).contains("end"), "{mark}");
        }
    }
}
