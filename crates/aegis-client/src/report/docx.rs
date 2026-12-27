//! DOCX report export (RPT-08, D45) rendered from [`ReportDoc`] via Weavon.
//!
//! The blocks become Weavon's document tree directly, not Markdown text: a
//! name like `CAN_RX_Buffer` stays as it is, and nothing somebody typed into
//! a project can turn into a link. Only descriptions have formatting.

use aegis_canvas::{Size, SvgOptions, to_svg};
use weavon::ast::{
    Alignment, Attr, Block as Node, Cell, ColSpec, ColWidth, Inline, ListAttributes,
    ListNumberDelim, ListNumberStyle, Pandoc, Row, Table, TableBody, TableHead, Target, Text,
};

use super::doc::{Block, ReportDoc, Run, Style};
use super::pdf::{CONTENT_W, Fonts, PdfError, column_widths};
use super::picture::Picture;
use super::xlsx::{xml_allows, xml_escape, zip};
use crate::i18n::Catalog;
use crate::phrase::Phrase;

/// The look of the document: landscape A4, because the risk tables have up
/// to eleven columns, and one style for each kind of block.
const STYLES: &str = include_str!("../../assets/docx/styles.xml");
/// The largest picture in points: it leaves room for its heading and caption
/// on the page.
const MAX_PICTURE: (f32, f32) = (660.0, 360.0);
const MAX_LOGO: (f32, f32) = (160.0, 60.0);

/// `text` without the characters XML cannot hold; a line break stays a line
/// break.
fn inlines(text: &str) -> Vec<Inline> {
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if i > 0 {
            out.push(Inline::LineBreak);
        }
        let line = line.replace(|c| !xml_allows(c), "");
        out.push(Inline::Str(line.into()));
    }
    out
}

fn muted(text: &str) -> Node {
    Node::Para(vec![Inline::Emph(inlines(text))])
}

fn formatted(runs: &[Run]) -> Node {
    let run = |run: &Run| {
        let mut text = inlines(&run.text);
        for (on, wrap) in [
            (run.look.struck, Inline::Strikeout as fn(_) -> _),
            (run.look.italic, Inline::Emph),
            (run.look.bold, Inline::Strong),
        ] {
            if on {
                text = vec![wrap(text)];
            }
        }
        text
    };
    Node::Para(runs.iter().flat_map(run).collect())
}

fn row<'a>(cells: impl Iterator<Item = &'a str>) -> Row {
    Row {
        cells: cells
            .map(|text| Cell {
                content: vec![Node::Plain(inlines(text))],
                ..Cell::default()
            })
            .collect(),
        ..Row::default()
    }
}

/// A table with the column widths of the PDF, so no word is cut in the
/// middle.
fn table(fonts: &mut Fonts, headers: &[String], rows: &[Vec<String>]) -> Node {
    let col_specs = column_widths(fonts, headers, rows)
        .into_iter()
        .map(|w| ColSpec {
            align: Alignment::AlignDefault,
            width: ColWidth::ColWidth(f64::from(w / CONTENT_W)),
        })
        .collect();
    Node::Table(Box::new(Table {
        col_specs,
        head: TableHead {
            rows: vec![row(headers.iter().map(String::as_str))],
            ..TableHead::default()
        },
        bodies: vec![TableBody {
            body: rows
                .iter()
                .map(|cells| {
                    row((0..headers.len()).map(|i| cells.get(i).map_or("", String::as_str)))
                })
                .collect(),
            ..TableBody::default()
        }],
        ..Table::default()
    }))
}

/// A paragraph with the picture. The bytes go into `media` under a name the
/// document refers to.
fn picture(
    media: &mut weavon::MediaBag,
    n: &mut usize,
    picture: Picture,
    alt: &str,
    max: (f32, f32),
) -> Node {
    *n += 1;
    let (w, h) = picture.fit(max);
    let name = format!("picture-{n}");
    media.insert(
        name.as_str(),
        weavon::MediaItem {
            mime_type: picture.media_type.into(),
            contents: picture.bytes,
        },
    );
    let points = |key: &str, v: f32| (Text::from(key), Text::from(format!("{v:.2}pt")));
    Node::Para(vec![Inline::Image(Box::new((
        Attr::new(
            "",
            Vec::new(),
            vec![points("width", w), points("height", h)],
        ),
        inlines(alt),
        Target::new(name, ""),
    )))])
}

/// Blocks as nodes of Weavon's document tree, their pictures in `media`; `n`
/// counts the pictures.
fn nodes(
    blocks: &[Block],
    fonts: &mut Fonts,
    media: &mut weavon::MediaBag,
    n: &mut usize,
    words: &Catalog,
) -> Vec<Node> {
    let mut out = Vec::new();
    for block in blocks {
        match block {
            Block::Heading(level, text) => out.push(Node::Header(Box::new((
                i64::from((*level).clamp(1, 6)),
                Attr::default(),
                inlines(text),
            )))),
            Block::Paragraph(text, Style::Draft) => {
                out.push(Node::BlockQuote(vec![Node::Para(vec![Inline::Strong(
                    inlines(text),
                )])]));
            }
            Block::Paragraph(text, Style::Muted) => out.push(muted(text)),
            Block::Paragraph(text, Style::Normal) => out.push(Node::Para(inlines(text))),
            Block::Text(runs) => out.push(formatted(runs)),
            Block::List { start, items } => {
                let items = items.iter().map(|item| nodes(item, fonts, media, n, words));
                let items = items.collect();
                out.push(match start {
                    None => Node::BulletList(items),
                    Some(start) => {
                        let attributes = ListAttributes {
                            start: i64::try_from(*start).unwrap_or(1),
                            style: ListNumberStyle::Decimal,
                            delim: ListNumberDelim::Period,
                        };
                        Node::OrderedList(Box::new((attributes, items)))
                    }
                });
            }
            Block::Table { headers, rows } if headers.is_empty() => {}
            Block::Table { headers, rows } => out.push(table(fonts, headers, rows)),
            Block::Preformatted(text) => {
                let text = text.replace(|c| !xml_allows(c), "");
                out.push(Node::CodeBlock(Box::new((Attr::default(), text.into()))));
            }
            Block::Figure(figure) => {
                for panel in &figure.panels {
                    let size = Size::new(panel.size.0, panel.size.1);
                    let svg = to_svg(&panel.list, size, &SvgOptions::light());
                    let Some(mut drawing) = Picture::draw_svg(&svg) else {
                        out.push(muted(&panel.caption));
                        continue;
                    };
                    // A panel is measured in points, an SVG in pixels.
                    drawing.size = panel.size;
                    out.push(muted(&panel.caption));
                    out.push(picture(media, n, drawing, &panel.caption, MAX_PICTURE));
                }
                if figure.omitted > 0 {
                    let omitted = figure.omitted.to_string();
                    out.push(muted(
                        &words.tr_with("report-figure-omitted", &[("n", &omitted)]),
                    ));
                }
            }
            Block::Image(image) => {
                let drawing = Picture::read(&image.bytes);
                let caption = image.caption(drawing.is_some(), words);
                if let Some(drawing) = drawing {
                    let max = if image.logo { MAX_LOGO } else { MAX_PICTURE };
                    out.push(picture(media, n, drawing, &image.alt, max));
                }
                out.extend(caption.as_deref().map(muted));
            }
        }
    }
    out
}

/// The empty Word file whose page, styles and footer the report takes over.
/// The footer has the mark of the report on the left and the page number on
/// the right.
fn template(doc: &ReportDoc) -> Vec<u8> {
    const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    const RELS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
    let field = |name: &str| {
        format!(
            "</w:t></w:r><w:fldSimple w:instr=\" {name} \"><w:r><w:t>1</w:t></w:r></w:fldSimple><w:r><w:t xml:space=\"preserve\">"
        )
    };
    // The words around the two numbers depend on the language, so the
    // numbers go in as marks first.
    let page = xml_escape(
        &doc.words()
            .tr_with("report-page-of", &[("n", "{page}"), ("total", "{pages}")]),
    )
    .replace("{page}", &field("PAGE"))
    .replace("{pages}", &field("NUMPAGES"));
    let mark = xml_escape(&doc.watermark);
    let parts = [
        ("[Content_Types].xml", r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/footer1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml"/></Types>"#.to_owned()),
        ("_rels/.rels", format!(r#"<Relationships xmlns="{RELS}"><Relationship Id="rId1" Type="{R}/officeDocument" Target="word/document.xml"/></Relationships>"#)),
        ("word/_rels/document.xml.rels", format!(r#"<Relationships xmlns="{RELS}"><Relationship Id="rId1" Type="{R}/styles" Target="styles.xml"/><Relationship Id="rId2" Type="{R}/footer" Target="footer1.xml"/></Relationships>"#)),
        ("word/document.xml", format!(r#"<w:document xmlns:w="{W}" xmlns:r="{R}"><w:body><w:sectPr><w:footerReference w:type="default" r:id="rId2"/><w:pgSz w:w="16838" w:h="11906" w:orient="landscape"/><w:pgMar w:top="1134" w:right="1134" w:bottom="1134" w:left="1134" w:header="567" w:footer="567" w:gutter="0"/></w:sectPr></w:body></w:document>"#)),
        ("word/styles.xml", STYLES.to_owned()),
        ("word/footer1.xml", format!(r#"<w:ftr xmlns:w="{W}"><w:p><w:pPr><w:pStyle w:val="Footer"/></w:pPr><w:r><w:t xml:space="preserve">{mark}</w:t></w:r><w:r><w:tab/></w:r><w:r><w:t xml:space="preserve">{page}</w:t></w:r></w:p></w:ftr>"#)),
    ];
    zip(&parts.map(|(name, text)| (name.to_owned(), text.into_bytes())))
}

/// Weavon was built without its Word format; a packaging mistake.
const NO_WRITER: Phrase = Phrase::Fixed("this build cannot write Word documents");

/// Renders a [`ReportDoc`] into a Microsoft Word `.docx` (OOXML) byte buffer
/// using Weavon (RPT-08, D45).
///
/// # Errors
///
/// Weavon's DOCX writer or a font failed; neither depends on the project.
pub fn report_docx(doc: &ReportDoc) -> Result<Vec<u8>, Phrase> {
    const TEMPLATE: &str = "template.docx";
    let failed = |e: &dyn std::fmt::Display| Phrase::new("docx-error-write").with("detail", e);
    let Some(weavon::Writer::Binary(writer)) = weavon::formats::writer("docx") else {
        return Err(NO_WRITER);
    };
    // The writer sees this one file and nothing of the computer or network.
    let mut host = weavon::PureHost::sandboxed();
    host.files.insert(TEMPLATE.into(), template(doc));
    let mut ctx = weavon::Context::new(Box::new(host)).with_compat(weavon::CompatMode::Native);
    let mut fonts = Fonts::new().map_err(|e: PdfError| failed(&e))?;
    let tree = Pandoc {
        blocks: nodes(
            &doc.blocks,
            &mut fonts,
            &mut ctx.media,
            &mut 0,
            &doc.words(),
        ),
        ..Pandoc::default()
    };
    let mut options = weavon::WriterOptions::default();
    options.reference_doc = Some(TEMPLATE.into());
    writer
        .write(&tree, &options, &mut ctx)
        .map_err(|e| failed(&e))
}
