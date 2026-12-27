//! The TARA report as one self-contained HTML file (RPT-01). It renders the
//! shared [`ReportDoc`] so HTML and PDF come from the same blocks, with a
//! table of contents and anchor ids on every heading (ADR 0056).
//!
//! No network and no scripts: the file opens from disk and prints to PDF in
//! any browser. The attack-tree panels are inline SVG drawn by the same
//! display list the PDF embeds.

use std::fmt::Write as _;

use aegis_canvas::{Size as CanvasSize, SvgOptions, to_svg};

use crate::i18n::Catalog;
use crate::workspace::Workspace;

use super::doc::{Block, Figure, Image, ReportDoc, Run, Style};
use super::profile::ReportOptions;
use super::{ReportContext, esc};

const STYLE: &str = r"
body{font-family:Segoe UI,Helvetica,Arial,sans-serif;color:#1D2733;margin:32px auto;max-width:1100px;line-height:1.45}
h1{font-size:28px;margin:0 0 4px}h2{font-size:20px;border-bottom:2px solid #1D2733;padding-bottom:4px;margin-top:36px}
h3{font-size:16px;margin:20px 0 6px}
table{border-collapse:collapse;width:100%;margin:8px 0 16px;font-size:13px}
th,td{border:1px solid #C3CBD3;padding:4px 8px;text-align:left;vertical-align:top}th{background:#F3F5F7}
.muted{color:#5B6875}.draft{color:#D55E00;font-weight:700}
nav.toc{border:1px solid #C3CBD3;background:#F3F5F7;padding:12px 16px;margin:16px 0}
nav.toc ul{list-style:none;margin:0;padding:0}nav.toc li{margin:2px 0}
.mark{position:fixed;bottom:6px;right:12px;font-size:11px;color:#5B6875}
.svg{border:1px solid #C3CBD3;margin:8px 0;overflow:auto}.svg svg{max-width:100%;height:auto}
pre{background:#F3F5F7;padding:8px;font-size:12px;white-space:pre-wrap}
figure.img{margin:8px 0}.img img{max-width:100%}.img img.logo{max-height:80px}
ul,ol{margin:4px 0 12px;padding-left:24px}nav.toc ul{padding:0}li p{margin:2px 0}
@media print{h2{page-break-before:always}.svg{border:none}nav.toc{page-break-after:always}}
";

fn heading_html(level: u8, text: &str, id: Option<&str>) -> String {
    let anchor = id.map_or_else(String::new, |i| format!("<a id=\"{i}\"></a>"));
    format!("{anchor}<h{level}>{}</h{level}>\n", esc(text))
}

fn paragraph_html(text: &str, style: Style) -> String {
    let class = match style {
        Style::Normal => "",
        Style::Muted => " class=\"muted\"",
        Style::Draft => " class=\"draft\"",
    };
    format!("<p{class}>{}</p>\n", esc(text))
}

fn text_html(runs: &[Run]) -> String {
    let mut out = String::from("<p>");
    for run in runs {
        let tags = [
            (run.look.bold, "strong"),
            (run.look.italic, "em"),
            (run.look.struck, "s"),
        ];
        let on = || tags.iter().filter(|(on, _)| *on).map(|(_, tag)| tag);
        on().for_each(|tag| out.push_str(&format!("<{tag}>")));
        out.push_str(&esc(&run.text));
        on().rev()
            .for_each(|tag| out.push_str(&format!("</{tag}>")));
    }
    out + "</p>\n"
}

fn list_html(start: Option<usize>, items: &[Vec<Block>], words: &Catalog) -> String {
    let (open, close) = match start {
        Some(start) => (format!("<ol start=\"{start}\">"), "</ol>\n"),
        None => ("<ul>".to_owned(), "</ul>\n"),
    };
    let mut out = open;
    for item in items {
        let inner: String = item.iter().map(|b| block_html(b, None, words)).collect();
        let _ = writeln!(out, "<li>{inner}</li>");
    }
    out + close
}

fn block_html(block: &Block, anchor: Option<&str>, words: &Catalog) -> String {
    match block {
        Block::Heading(level, text) => heading_html(*level, text, anchor),
        Block::Paragraph(text, style) => paragraph_html(text, *style),
        Block::Text(runs) => text_html(runs),
        Block::List { start, items } => list_html(*start, items, words),
        Block::Table { headers, rows } => table_html(headers, rows),
        Block::Preformatted(text) => format!("<pre>{}</pre>\n", esc(text)),
        Block::Figure(figure) => figure_html(figure, words),
        Block::Image(image) => image_html(image, words),
    }
}

fn table_html(headers: &[String], rows: &[Vec<String>]) -> String {
    let mut out = String::new();
    out.push_str("<table><tr>");
    for h in headers {
        let _ = write!(out, "<th>{}</th>", esc(h));
    }
    out.push_str("</tr>\n");
    for row in rows {
        out.push_str("<tr>");
        for cell in row {
            let _ = write!(out, "<td>{}</td>", esc(cell));
        }
        out.push_str("</tr>\n");
    }
    out.push_str("</table>\n");
    out
}

fn figure_html(figure: &Figure, words: &Catalog) -> String {
    let mut out = String::new();
    for panel in &figure.panels {
        let _ = writeln!(out, "<p class=\"muted\">{}</p>", esc(&panel.caption));
        let svg = to_svg(
            &panel.list,
            CanvasSize::new(panel.size.0, panel.size.1),
            &SvgOptions::light(),
        );
        let _ = writeln!(out, "<div class=\"svg\">{svg}</div>");
    }
    if figure.omitted > 0 {
        let _ = writeln!(
            out,
            "<p class=\"muted\">{}</p>",
            esc(&words.tr_with(
                "report-figure-omitted",
                &[("n", &figure.omitted.to_string())]
            ))
        );
    }
    out
}

fn image_html(image: &Image, words: &Catalog) -> String {
    use base64::Engine as _;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&image.bytes);
    let caption = image.caption(true, words).map_or_else(String::new, |text| {
        format!("<figcaption class=\"muted\">{}</figcaption>", esc(&text))
    });
    format!(
        "<figure class=\"img\"><img{} src=\"data:{};base64,{b64}\" alt=\"{}\">{caption}</figure>\n",
        if image.logo { " class=\"logo\"" } else { "" },
        esc(&image.media_type),
        esc(&image.alt)
    )
}

/// Renders a document to HTML. O(blocks).
pub(super) fn render_html(doc: &ReportDoc) -> String {
    // Pass 1: assign anchor ids in block order and collect the level-2
    // headings for the table of contents.
    let mut anchors: Vec<Option<String>> = Vec::with_capacity(doc.blocks.len());
    let mut toc: Vec<(String, String)> = Vec::new();
    let mut n = 0usize;
    for block in &doc.blocks {
        match block {
            Block::Heading(level, text) => {
                n += 1;
                let id = format!("sec-{n}");
                if *level == 2 {
                    toc.push((id.clone(), text.clone()));
                }
                anchors.push(Some(id));
            }
            _ => anchors.push(None),
        }
    }

    let words = doc.words();
    let mut out = String::with_capacity(64 * 1024);
    let _ = write!(
        out,
        "<!doctype html>\n<html lang=\"{}\"><head><meta charset=\"utf-8\"><title>{}</title><style>{STYLE}</style></head><body>\n",
        esc(&doc.language),
        esc(&doc.title)
    );
    let _ = writeln!(out, "<div class=\"mark\">{}</div>", esc(&doc.watermark));

    if !toc.is_empty() {
        let _ = writeln!(
            out,
            "<nav class=\"toc\"><strong>{}</strong><ul>",
            esc(&words.tr("report-html-contents"))
        );
        for (id, text) in &toc {
            let _ = writeln!(out, "<li><a href=\"#{id}\">{}</a></li>", esc(text));
        }
        out.push_str("</ul></nav>\n");
    }

    for (block, anchor) in doc.blocks.iter().zip(&anchors) {
        out.push_str(&block_html(block, anchor.as_deref(), &words));
    }
    let _ = writeln!(
        out,
        "<p class=\"muted\">{}</p></body></html>",
        esc(&words.tr("generated-by"))
    );
    out
}

/// The full TARA report as one HTML document, every section, no filters.
/// Time O(project size).
#[must_use]
pub fn report_html(ws: &Workspace, ctx: &ReportContext) -> String {
    report_html_with_options(ws, ctx, &ReportOptions::default())
}

/// The report as HTML for a profile (sections, filters, language, branding).
/// Time O(project size).
#[must_use]
pub fn report_html_with_options(
    ws: &Workspace,
    ctx: &ReportContext,
    opts: &ReportOptions,
) -> String {
    render_html(&super::doc::report_doc_with_options(ws, ctx, opts))
}
