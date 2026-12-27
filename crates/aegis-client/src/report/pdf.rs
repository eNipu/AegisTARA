//! The TARA report laid out on A4 pages and written as a PDF (job 050,
//! ADR 0044). Since ADR 0056 the document model is shared with the HTML and
//! XLSX writers: this module only lays out and renders a [`ReportDoc`].
//!
//! Three steps, each small and testable:
//!
//! 1. [`super::doc::report_doc`] turns the analysis into blocks.
//! 2. `layout` places the blocks on A4 pages: greedy line wrapping with the
//!    real glyph widths of the embedded font, long words broken at the
//!    column edge, tables that continue on the next page with their header
//!    row repeated, and a row that is taller than a page split line by line.
//! 3. `render` writes the pages with `krilla`, adds the footer (the
//!    classification mark, the exporter and "Page n of N") and embeds the
//!    subsets of the font.
//!
//! The output is a function of the analysis and the [`ReportContext`] only,
//! so the same input gives the same bytes (rule P4).
//!
//! Text is placed left to right, glyph by glyph, with no kerning, ligatures
//! or right to left support. That fits the report (Latin and Japanese
//! scripts, names and numbers) and avoids the text shaper that `krilla` can
//! bring along, which is unmaintained (advisory RUSTSEC-2026-0206). A
//! character the fonts do not have is printed as `?`.
//!
//! Time and memory: O(project size). R6: the page count is capped by
//! [`MAX_PAGES`].

use std::collections::HashMap;
use std::sync::Arc;

use krilla::Document;
use krilla::color::rgb;
use krilla::destination::XyzDestination;
use krilla::geom::{PathBuilder, Point, Rect, Size, Transform};
use krilla::image::Image as PdfImage;
use krilla::metadata::{DateTime, Metadata};
use krilla::num::NormalizedF32;
use krilla::outline::{Outline, OutlineNode};
use krilla::page::PageSettings;
use krilla::paint::{Fill, FillRule, Stroke as PdfStroke, StrokeDash};
use krilla::text::{Font, GlyphId, KrillaGlyph, Tag};
use skrifa::instance::{Location, LocationRef, Size as FontSize};
use skrifa::{FontRef, MetadataProvider};
use unicode_linebreak::{BreakOpportunity, linebreaks};

use aegis_canvas::{Align, DisplayList, Item as CanvasItem, Paint, SvgTheme};

use super::ReportContext;
use super::doc::{Block, Figure, Image, Look, ReportDoc, Run, Style};
use super::picture::Picture;
use super::profile::ReportOptions;
use crate::i18n::Catalog;
use crate::workspace::Workspace;

pub(super) const REGULAR: &[u8] = include_bytes!("../../assets/fonts/Inter-Regular.otf");
pub(super) const BOLD: &[u8] = include_bytes!("../../assets/fonts/Inter-Bold.otf");
/// Noto Sans JP (OFL-1.1), the fallback for characters Inter does not carry
/// (Japanese and other CJK). Only the used glyphs are embedded in each PDF.
pub(super) const CJK: &[u8] = include_bytes!("../../assets/fonts/NotoSansJP-Variable.ttf");

/// Most pages a report may have. A project that needs more is cut off with a
/// sentence on the last page (R6).
pub const MAX_PAGES: usize = 2000;

// ---- fonts and measuring --------------------------------------------------

/// One face: its bytes for krilla, and its metrics for measuring.
struct Face {
    font: Font,
    parsed: FontRef<'static>,
    units_per_em: f32,
    /// The weight, for the face that has them all in one file.
    location: Location,
    /// char -> glyph and advance in em, or `None` when the face lacks the
    /// character. Lookup only, never iterated (P4).
    cache: HashMap<char, Option<(u32, f32)>>,
}

impl Face {
    /// A face; `weight` picks one from a file with many.
    fn new(bytes: &'static [u8], weight: Option<f32>) -> Result<Face, PdfError> {
        let weights: Vec<_> = weight.map(|w| (Tag::new(b"wght"), w)).into_iter().collect();
        let font = Font::new_variable(bytes.into(), 0, &weights).ok_or(PdfError::Font)?;
        let parsed = FontRef::new(bytes).map_err(|_| PdfError::Font)?;
        let location = parsed.axes().location(weight.map(|w| ("wght", w)));
        let units_per_em = f32::from(
            parsed
                .metrics(FontSize::unscaled(), LocationRef::default())
                .units_per_em,
        );
        Ok(Face {
            font,
            parsed,
            units_per_em,
            location,
            cache: HashMap::new(),
        })
    }

    /// The glyph and advance (in em) of `c`, or `None` when this face does
    /// not have the character.
    fn glyph(&mut self, c: char) -> Option<(u32, f32)> {
        if let Some(g) = self.cache.get(&c) {
            return *g;
        }
        let found = self
            .parsed
            .charmap()
            .map(c)
            .filter(|g| g.to_u32() != 0)
            .map(|gid| {
                let advance = self
                    .parsed
                    .glyph_metrics(FontSize::unscaled(), &self.location)
                    .advance_width(gid)
                    .unwrap_or(0.0);
                (gid.to_u32(), advance / self.units_per_em)
            });
        self.cache.insert(c, found);
        found
    }
}

pub(super) struct Fonts {
    regular: Face,
    bold: Face,
    cjk: Face,
    cjk_bold: Face,
}

impl Fonts {
    pub(super) fn new() -> Result<Fonts, PdfError> {
        Ok(Fonts {
            regular: Face::new(REGULAR, None)?,
            bold: Face::new(BOLD, None)?,
            // Its default weight is the thinnest.
            cjk: Face::new(CJK, Some(400.0))?,
            cjk_bold: Face::new(CJK, Some(700.0))?,
        })
    }

    /// The glyph and advance (in em) of `c`, with the CJK fallback, then `?`
    /// in the primary face. The bool says whether the glyph comes from the
    /// CJK face, so a run can be split by font.
    fn glyph(&mut self, bold: bool, c: char) -> (bool, u32, f32) {
        let (primary, cjk) = if bold {
            (&mut self.bold, &mut self.cjk_bold)
        } else {
            (&mut self.regular, &mut self.cjk)
        };
        if let Some(g) = primary.glyph(c) {
            return (false, g.0, g.1);
        }
        if let Some(g) = cjk.glyph(c) {
            return (true, g.0, g.1);
        }
        let q = primary.glyph('?').unwrap_or((0, 0.5));
        (false, q.0, q.1)
    }

    /// Width of `text` at `size` points, with the CJK fallback.
    fn width(&mut self, bold: bool, text: &str, size: f32) -> f32 {
        text.chars().map(|c| self.glyph(bold, c).2).sum::<f32>() * size
    }
}

// ---- layout ---------------------------------------------------------------

const PAGE_W: f32 = 595.28;
const PAGE_H: f32 = 841.89;
const MARGIN: f32 = 48.0;
const FOOTER_H: f32 = 30.0;
pub(crate) const CONTENT_W: f32 = PAGE_W - 2.0 * MARGIN;
const BOTTOM: f32 = PAGE_H - MARGIN - FOOTER_H;
const BODY: f32 = 9.5;
const TABLE: f32 = 7.5;
const CELL_PAD: f32 = 3.0;

#[derive(Clone, Copy)]
enum Ink {
    Black,
    Grey,
    Red,
}

/// How a run of text is printed.
#[derive(Clone, Copy)]
struct Print {
    size: f32,
    look: Look,
    ink: Ink,
}

impl Print {
    fn new(size: f32, bold: bool, ink: Ink) -> Print {
        let look = Look {
            bold,
            ..Look::default()
        };
        Print { size, look, ink }
    }
}

enum Item {
    Text {
        x: f32,
        y: f32,
        print: Print,
        text: String,
    },
    /// A filled rectangle (header rows).
    Shade { x: f32, y: f32, w: f32, h: f32 },
    /// A thin rule.
    Rule { x1: f32, x2: f32, y: f32 },
    /// A framed drawing (a figure panel).
    Diagram {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        list: Arc<DisplayList>,
    },
    /// A decoded raster or rasterized SVG image (job 073, RPT-06).
    RasterImage {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        image: PdfImage,
    },
}

struct Pages {
    pages: Vec<Vec<Item>>,
    /// Level, text, page and height of each heading, for the bookmarks.
    headings: Vec<(u8, String, usize, f32)>,
    y: f32,
    truncated: bool,
}

impl Pages {
    fn new() -> Pages {
        Pages {
            pages: vec![Vec::new()],
            headings: Vec::new(),
            y: MARGIN,
            truncated: false,
        }
    }

    fn new_page(&mut self) {
        if self.pages.len() >= MAX_PAGES {
            self.truncated = true;
            return;
        }
        self.pages.push(Vec::new());
        self.y = MARGIN;
    }

    fn room(&self) -> f32 {
        BOTTOM - self.y
    }

    fn push(&mut self, item: Item) {
        if !self.truncated
            && let Some(page) = self.pages.last_mut()
        {
            page.push(item);
        }
    }
}

/// As [`wrap_runs`], for a text with one look.
fn wrap(fonts: &mut Fonts, bold: bool, text: &str, size: f32, width: f32) -> Vec<String> {
    let run = Run {
        text: text.to_owned(),
        look: Look {
            bold,
            ..Look::default()
        },
    };
    wrap_runs(fonts, &[run], size, width)
        .into_iter()
        .map(|line| line.into_iter().map(|run| run.text).collect())
        .collect()
}

/// Splits a text into lines no wider than `width` where Unicode allows it:
/// at spaces, and between Japanese characters except before a `。` and the
/// like. What is wider than a line on its own is cut at the edge. Several
/// spaces count as one. O(chars).
fn wrap_runs(fonts: &mut Fonts, runs: &[Run], size: f32, width: f32) -> Vec<Vec<Run>> {
    let text: String = runs.iter().map(|run| run.text.as_str()).collect();
    let mut chars = runs
        .iter()
        .flat_map(|run| run.text.chars().map(|c| (c, run.look)));
    let mut lines: Vec<Vec<Run>> = vec![Vec::new()];
    let mut used = 0.0;
    let mut from = 0;
    for (to, kind) in linebreaks(&text) {
        let len = text.get(from..to).map_or(0, |part| part.chars().count());
        from = to;
        // The part up to the next possible break, and its width without the
        // space that ends it.
        let part: Vec<(char, Look, f32)> = chars
            .by_ref()
            .take(len)
            .map(|(c, look)| (c, look, fonts.glyph(look.bold, c).2 * size))
            .collect();
        let end = part.iter().rposition(|(c, ..)| !c.is_whitespace());
        let solid: f32 = part
            .iter()
            .take(end.map_or(0, |e| e + 1))
            .map(|p| p.2)
            .sum();
        if used > 0.0 && used + solid > width {
            lines.push(Vec::new());
            used = 0.0;
        }
        for (c, look, w) in part {
            let last = lines.last().and_then(|line| line.last());
            let space = c.is_whitespace();
            if space && last.is_none_or(|run| run.text.ends_with(' ')) {
                continue;
            }
            if !space && used > 0.0 && used + w > width {
                lines.push(Vec::new());
                used = 0.0;
            }
            let c = if space { ' ' } else { c };
            if let Some(line) = lines.last_mut() {
                match line.last_mut() {
                    Some(run) if run.look == look => run.text.push(c),
                    _ => line.push(Run {
                        text: c.into(),
                        look,
                    }),
                }
            }
            used += if space {
                fonts.glyph(look.bold, ' ').2 * size
            } else {
                w
            };
        }
        if kind == BreakOpportunity::Mandatory && to < text.len() {
            lines.push(Vec::new());
            used = 0.0;
        }
    }
    for line in &mut lines {
        if let Some(run) = line.last_mut() {
            run.text.truncate(run.text.trim_end().len());
        }
    }
    lines
}

fn leading(size: f32) -> f32 {
    size * 1.4
}

fn text_block(p: &mut Pages, fonts: &mut Fonts, text: &str, print: Print, x: f32, width: f32) {
    let size = print.size;
    for text in wrap(fonts, print.look.bold, text, size, width) {
        if p.room() < leading(size) {
            p.new_page();
        }
        let y = p.y + size;
        p.push(Item::Text { x, y, print, text });
        p.y += leading(size);
    }
}

/// A paragraph with formatting, from `x` to the right margin.
fn formatted(p: &mut Pages, fonts: &mut Fonts, runs: &[Run], x: f32) {
    for line in wrap_runs(fonts, runs, BODY, MARGIN + CONTENT_W - x) {
        if p.room() < leading(BODY) {
            p.new_page();
        }
        let (mut at, y) = (x, p.y + BODY);
        for Run { text, look } in line {
            let print = Print {
                size: BODY,
                look,
                ink: Ink::Black,
            };
            let x = at;
            at += fonts.width(look.bold, &text, BODY);
            p.push(Item::Text { x, y, print, text });
        }
        p.y += leading(BODY);
    }
    p.y += 4.0;
}

/// A list whose marks begin at `x`. The items have one indent, so that
/// their text lines up.
fn list(
    p: &mut Pages,
    fonts: &mut Fonts,
    (start, items): (Option<usize>, &[Vec<Block>]),
    x: f32,
    words: &Catalog,
) {
    let mark = |ix| Block::mark(start, ix);
    let widest = fonts.width(false, &mark(items.len().saturating_sub(1)), BODY);
    // Very deep lists stop moving to the right; half the page stays for text.
    let inner = (x + widest + 6.0).min(MARGIN + CONTENT_W / 2.0);
    for (ix, item) in items.iter().enumerate() {
        if p.room() < leading(BODY) {
            p.new_page();
        }
        p.push(Item::Text {
            x: inner - 6.0 - fonts.width(false, &mark(ix), BODY),
            y: p.y + BODY,
            print: Print::new(BODY, false, Ink::Black),
            text: mark(ix),
        });
        if item.is_empty() {
            p.y += leading(BODY);
        }
        for block in item {
            place(p, fonts, block, inner, words);
        }
    }
}

fn heading(p: &mut Pages, fonts: &mut Fonts, level: u8, text: &str) {
    let (size, before, after) = match level {
        1 => (20.0, 0.0, 6.0),
        2 => (14.0, 16.0, 4.0),
        _ => (10.5, 10.0, 2.0),
    };
    // Keep a heading with at least two lines of what follows.
    if p.room() < before + leading(size) + 5.0 * leading(BODY) && p.y > MARGIN {
        p.new_page();
    } else if p.y > MARGIN {
        p.y += before;
    }
    let page = p.pages.len() - 1;
    p.headings.push((level, text.to_owned(), page, p.y));
    let print = Print::new(size, true, Ink::Black);
    text_block(p, fonts, text, print, MARGIN, CONTENT_W);
    p.y += after;
}

/// Column widths in points. Every column is at least as wide as its longest
/// header word (so a heading is never cut in the middle) and as its longest
/// short content word; what is left over is shared in proportion to how much
/// text each column holds. If even the minimums do not fit, they are scaled
/// down together. O(cells).
pub(super) fn column_widths(
    fonts: &mut Fonts,
    headers: &[String],
    rows: &[Vec<String>],
) -> Vec<f32> {
    let n = headers.len().max(1);
    let mut min = Vec::with_capacity(n);
    let mut weight = Vec::with_capacity(n);
    for (i, header) in headers.iter().enumerate() {
        let head_word = header
            .split_whitespace()
            .map(|w| fonts.width(true, w, TABLE))
            .fold(0.0_f32, f32::max);
        let body_word = rows
            .iter()
            .filter_map(|r| r.get(i))
            .flat_map(|c| c.split_whitespace())
            .map(|w| fonts.width(false, w, TABLE))
            .fold(0.0_f32, f32::max)
            .min(60.0);
        min.push(head_word.max(body_word) + 2.0 * CELL_PAD + 1.0);
        let longest = rows
            .iter()
            .filter_map(|r| r.get(i))
            .map(|c| c.chars().count())
            .max()
            .unwrap_or(1)
            .max(header.chars().count().min(14));
        #[allow(clippy::cast_precision_loss)]
        weight.push(longest.clamp(5, 48) as f32);
    }
    let min_sum: f32 = min.iter().sum();
    if min_sum >= CONTENT_W {
        return min.iter().map(|m| m * CONTENT_W / min_sum).collect();
    }
    let spare = CONTENT_W - min_sum;
    let weight_sum: f32 = weight.iter().sum();
    min.iter()
        .zip(&weight)
        .map(|(m, w)| m + spare * w / weight_sum)
        .collect()
}

fn table_header(p: &mut Pages, fonts: &mut Fonts, headers: &[String], widths: &[f32]) {
    let lines: Vec<Vec<String>> = headers
        .iter()
        .zip(widths)
        .map(|(h, w)| wrap(fonts, true, h, TABLE, w - 2.0 * CELL_PAD))
        .collect();
    let rows = lines.iter().map(Vec::len).max().unwrap_or(1);
    #[allow(clippy::cast_precision_loss)]
    let height = rows as f32 * leading(TABLE) + 2.0 * CELL_PAD;
    p.push(Item::Shade {
        x: MARGIN,
        y: p.y,
        w: CONTENT_W,
        h: height,
    });
    let mut x = MARGIN;
    for (cell, w) in lines.iter().zip(widths) {
        for (i, line) in cell.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let y = p.y + CELL_PAD + TABLE + i as f32 * leading(TABLE);
            p.push(Item::Text {
                x: x + CELL_PAD,
                y,
                print: Print::new(TABLE, true, Ink::Black),
                text: line.clone(),
            });
        }
        x += w;
    }
    p.y += height;
}

fn table_block(
    p: &mut Pages,
    fonts: &mut Fonts,
    headers: &[String],
    rows: &[Vec<String>],
    words: &Catalog,
) {
    if rows.is_empty() {
        let print = Print::new(BODY, false, Ink::Grey);
        text_block(p, fonts, &words.tr("none"), print, MARGIN, CONTENT_W);
        return;
    }
    let widths = column_widths(fonts, headers, rows);
    // The header and the first line of the first row stay together.
    if p.room() < 2.0 * leading(TABLE) + 4.0 * CELL_PAD + leading(TABLE) {
        p.new_page();
    }
    table_header(p, fonts, headers, &widths);
    for row in rows {
        let mut cells: Vec<std::vec::IntoIter<String>> = widths
            .iter()
            .enumerate()
            .map(|(i, w)| {
                let text = row.get(i).map_or("", String::as_str);
                wrap(fonts, false, text, TABLE, w - 2.0 * CELL_PAD).into_iter()
            })
            .collect();
        loop {
            // How many lines still wait, and how many fit on this page.
            let waiting = cells.iter().map(|c| c.len()).max().unwrap_or(0);
            if waiting == 0 {
                break;
            }
            let lines_fit = ((p.room() - 2.0 * CELL_PAD) / leading(TABLE)).floor();
            if lines_fit < 1.0 {
                p.new_page();
                if p.truncated {
                    return;
                }
                table_header(p, fonts, headers, &widths);
                continue;
            }
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let take = waiting.min(lines_fit as usize);
            #[allow(clippy::cast_precision_loss)]
            let height = take as f32 * leading(TABLE) + 2.0 * CELL_PAD;
            let mut x = MARGIN;
            for (cell, w) in cells.iter_mut().zip(&widths) {
                for i in 0..take {
                    let Some(line) = cell.next() else { break };
                    #[allow(clippy::cast_precision_loss)]
                    let y = p.y + CELL_PAD + TABLE + i as f32 * leading(TABLE);
                    p.push(Item::Text {
                        x: x + CELL_PAD,
                        y,
                        print: Print::new(TABLE, false, Ink::Black),
                        text: line,
                    });
                }
                x += w;
            }
            p.y += height;
            p.push(Item::Rule {
                x1: MARGIN,
                x2: MARGIN + CONTENT_W,
                y: p.y,
            });
        }
    }
    p.y += 6.0;
}

fn preformatted(p: &mut Pages, fonts: &mut Fonts, text: &str) {
    const INDENT: f32 = 4.0;
    for line in text.lines() {
        let spaces = line.chars().take_while(|c| *c == ' ').count();
        #[allow(clippy::cast_precision_loss)]
        let x = MARGIN + 6.0 + spaces as f32 * INDENT;
        let width = (CONTENT_W - (x - MARGIN)).max(60.0);
        let print = Print::new(TABLE + 1.0, false, Ink::Black);
        text_block(p, fonts, line.trim_start(), print, x, width);
    }
    p.y += 6.0;
}

/// Places the panels of a figure: a caption, then the frame. A panel never
/// splits across pages; it moves to the next page when it does not fit.
fn figure_block(p: &mut Pages, fonts: &mut Fonts, figure: &Figure, words: &Catalog) {
    let caption = Print::new(TABLE + 1.0, false, Ink::Grey);
    for panel in &figure.panels {
        let (w, h) = (
            panel.size.0.min(CONTENT_W),
            panel.size.1.min(BOTTOM - MARGIN - 20.0),
        );
        if p.room() < h + leading(caption.size) + 6.0 && p.y > MARGIN {
            p.new_page();
        }
        text_block(p, fonts, &panel.caption, caption, MARGIN, CONTENT_W);
        p.push(Item::Diagram {
            x: MARGIN,
            y: p.y,
            w,
            h,
            list: Arc::clone(&panel.list),
        });
        p.y += h + 8.0;
    }
    if figure.omitted > 0 {
        let omitted = figure.omitted.to_string();
        let note = words.tr_with("report-figure-omitted", &[("n", &omitted)]);
        text_block(p, fonts, &note, caption, MARGIN, CONTENT_W);
        p.y += 4.0;
    }
}

/// Places a logo or an attached figure (job 073, RPT-06) with its caption
/// below. A picture that cannot be drawn leaves its caption alone.
fn image_block(p: &mut Pages, fonts: &mut Fonts, image: &Image, words: &Catalog) {
    let picture = Picture::read(&image.bytes);
    if let Some(picture) = &picture {
        let (w, h) = picture.fit(if image.logo {
            (160.0, 60.0)
        } else {
            (CONTENT_W, 340.0)
        });
        if p.room() < h + leading(BODY) + 10.0 && p.y > MARGIN {
            p.new_page();
        }
        p.push(Item::RasterImage {
            x: MARGIN,
            y: p.y,
            w,
            h,
            image: picture.image.clone(),
        });
        p.y += h + 4.0;
    }
    if let Some(caption) = image.caption(picture.is_some(), words) {
        let print = Print::new(BODY, false, Ink::Grey);
        text_block(p, fonts, &caption, print, MARGIN, CONTENT_W);
    }
    p.y += 4.0;
}

/// Prints one block. Text and lists begin at `x`, everything else takes the
/// full width.
fn place(p: &mut Pages, fonts: &mut Fonts, block: &Block, x: f32, words: &Catalog) {
    match block {
        Block::Heading(level, text) => heading(p, fonts, *level, text),
        Block::Paragraph(text, style) => {
            let (bold, ink) = match style {
                Style::Normal => (false, Ink::Black),
                Style::Muted => (false, Ink::Grey),
                Style::Draft => (true, Ink::Red),
            };
            // A grey line often names what follows; keep them together.
            if *style == Style::Muted && p.room() < 2.0 * leading(BODY) + 4.0 {
                p.new_page();
            }
            let print = Print::new(BODY, bold, ink);
            text_block(p, fonts, text, print, x, MARGIN + CONTENT_W - x);
            p.y += 4.0;
        }
        Block::Text(runs) => formatted(p, fonts, runs, x),
        Block::List { start, items } => list(p, fonts, (*start, items), x, words),
        Block::Table { headers, rows } => table_block(p, fonts, headers, rows, words),
        Block::Preformatted(text) => preformatted(p, fonts, text),
        Block::Figure(figure) => figure_block(p, fonts, figure, words),
        Block::Image(image) => image_block(p, fonts, image, words),
    }
}

fn layout(doc: &ReportDoc, fonts: &mut Fonts) -> Pages {
    let words = doc.words();
    let mut p = Pages::new();
    for (n, block) in doc.blocks.iter().enumerate() {
        if p.truncated {
            break;
        }
        // A heading moves to the next page together with its drawing.
        if let (Block::Heading(..), Some(Block::Figure(figure))) = (block, doc.blocks.get(n + 1)) {
            let tall = figure.panels.first().map_or(0.0, |panel| panel.size.1) + 60.0;
            if p.room() < tall && tall < BOTTOM - MARGIN {
                p.new_page();
            }
        }
        place(&mut p, fonts, block, MARGIN, &words);
    }
    if p.truncated {
        p.pages.truncate(MAX_PAGES);
        if let Some(last) = p.pages.last_mut() {
            last.push(Item::Text {
                x: MARGIN,
                y: BOTTOM,
                print: Print::new(BODY, true, Ink::Red),
                text: words.tr("report-cut-off"),
            });
        }
    }
    p
}

// ---- writing the file -----------------------------------------------------

/// Why a PDF could not be made.
#[derive(Debug, thiserror::Error)]
pub enum PdfError {
    /// The embedded font could not be read. A build fault, not a user error.
    #[error("the report font could not be read")]
    Font,
    /// The PDF library refused the document.
    #[error("the PDF could not be written: {0}")]
    Write(String),
}

fn ink(i: Ink) -> rgb::Color {
    match i {
        Ink::Black => rgb::Color::new(20, 24, 31),
        Ink::Grey => rgb::Color::new(95, 105, 117),
        Ink::Red => rgb::Color::new(170, 40, 30),
    }
}

fn fill(color: rgb::Color) -> Fill {
    Fill {
        paint: color.into(),
        opacity: NormalizedF32::ONE,
        rule: FillRule::default(),
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_text(
    surface: &mut krilla::surface::Surface<'_>,
    fonts: &mut Fonts,
    bold: bool,
    x: f32,
    y: f32,
    size: f32,
    color: rgb::Color,
    text: &str,
) {
    // Split the run into consecutive glyphs of the same face (Inter or the
    // CJK fallback) and draw each segment with its own font, advancing x by
    // the real widths. Japanese and Latin can share one line.
    struct Run {
        cjk: bool,
        glyphs: Vec<KrillaGlyph>,
        width: f32,
    }
    let mut runs: Vec<Run> = Vec::new();
    for (at, c) in text.char_indices() {
        let (cjk, gid, advance) = fonts.glyph(bold, c);
        let glyph = KrillaGlyph::new(
            GlyphId::new(gid),
            advance,
            0.0,
            0.0,
            0.0,
            at..at + c.len_utf8(),
            None,
        );
        if let Some(last) = runs.last_mut()
            && last.cjk == cjk
        {
            last.glyphs.push(glyph);
            last.width += advance * size;
        } else {
            runs.push(Run {
                cjk,
                glyphs: vec![glyph],
                width: advance * size,
            });
        }
    }
    surface.set_fill(Some(fill(color)));
    let mut cx = x;
    for run in &runs {
        let face = match (run.cjk, bold) {
            (true, true) => &fonts.cjk_bold,
            (true, false) => &fonts.cjk,
            (false, true) => &fonts.bold,
            (false, false) => &fonts.regular,
        };
        let font = face.font.clone();
        surface.draw_glyphs(Point::from_xy(cx, y), &run.glyphs, font, text, size, false);
        cx += run.width;
    }
}

fn rectangle(
    surface: &mut krilla::surface::Surface<'_>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    c: rgb::Color,
) {
    let Some(rect) = Rect::from_xywh(x, y, w, h) else {
        return;
    };
    let mut b = PathBuilder::new();
    b.push_rect(rect);
    if let Some(path) = b.finish() {
        surface.set_fill(Some(fill(c)));
        surface.set_stroke(None);
        surface.draw_path(&path);
    }
}

/// A canvas color token as a PDF color (the light, print palette).
fn paint_color(paint: Paint) -> rgb::Color {
    let hex = SvgTheme::Light.hex(paint).trim_start_matches('#');
    let byte = |i: usize| u8::from_str_radix(hex.get(i..i + 2).unwrap_or("00"), 16).unwrap_or(0);
    rgb::Color::new(byte(0), byte(2), byte(4))
}

fn pdf_stroke(s: aegis_canvas::Stroke) -> PdfStroke {
    PdfStroke {
        paint: paint_color(s.paint).into(),
        width: s.width.max(0.3),
        dash: s.dashed.then(|| StrokeDash {
            array: vec![4.0, 3.0],
            offset: 0.0,
        }),
        ..PdfStroke::default()
    }
}

/// A rectangle with rounded corners as a path.
fn rounded_rect(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Option<krilla::geom::Path> {
    const KAPPA: f32 = 0.552_284_7;
    let r = radius.min(w / 2.0).min(h / 2.0).max(0.0);
    let mut b = PathBuilder::new();
    if r < 0.25 {
        b.push_rect(Rect::from_xywh(x, y, w, h)?);
        return b.finish();
    }
    let k = r * KAPPA;
    let (right, bottom) = (x + w, y + h);
    b.move_to(x + r, y);
    b.line_to(right - r, y);
    b.cubic_to(right - r + k, y, right, y + r - k, right, y + r);
    b.line_to(right, bottom - r);
    b.cubic_to(
        right,
        bottom - r + k,
        right - r + k,
        bottom,
        right - r,
        bottom,
    );
    b.line_to(x + r, bottom);
    b.cubic_to(x + r - k, bottom, x, bottom - r + k, x, bottom - r);
    b.line_to(x, y + r);
    b.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    b.close();
    b.finish()
}

/// Draws one panel: a frame, then the display list clipped to it.
#[allow(clippy::many_single_char_names)]
fn draw_diagram(
    surface: &mut krilla::surface::Surface<'_>,
    fonts: &mut Fonts,
    (x, y, w, h): (f32, f32, f32, f32),
    list: &DisplayList,
) {
    let Some(frame) = Rect::from_xywh(x, y, w, h) else {
        return;
    };
    let mut b = PathBuilder::new();
    b.push_rect(frame);
    let Some(frame_path) = b.finish() else { return };
    surface.set_fill(Some(fill(paint_color(Paint::Panel))));
    surface.set_stroke(Some(pdf_stroke(aegis_canvas::Stroke::solid(
        Paint::Rule,
        0.5,
    ))));
    surface.draw_path(&frame_path);
    surface.set_stroke(None);

    surface.push_clip_path(&frame_path, &FillRule::default());
    for item in &list.items {
        match item {
            CanvasItem::Rect {
                rect,
                fill: f,
                stroke,
                radius,
                ..
            } => {
                let Some(path) = rounded_rect(
                    x + rect.origin.x,
                    y + rect.origin.y,
                    rect.size.w,
                    rect.size.h,
                    *radius,
                ) else {
                    continue;
                };
                surface.set_fill(f.map(|p| fill(paint_color(p))));
                surface.set_stroke(stroke.map(pdf_stroke));
                surface.draw_path(&path);
            }
            CanvasItem::Curve {
                from,
                c1,
                c2,
                to,
                stroke,
            } => {
                let mut b = PathBuilder::new();
                b.move_to(x + from.x, y + from.y);
                b.cubic_to(x + c1.x, y + c1.y, x + c2.x, y + c2.y, x + to.x, y + to.y);
                if let Some(path) = b.finish() {
                    surface.set_fill(None);
                    surface.set_stroke(Some(pdf_stroke(*stroke)));
                    surface.draw_path(&path);
                }
            }
            CanvasItem::Polyline { points, stroke } => {
                let mut b = PathBuilder::new();
                for (i, pt) in points.iter().enumerate() {
                    if i == 0 {
                        b.move_to(x + pt.x, y + pt.y);
                    } else {
                        b.line_to(x + pt.x, y + pt.y);
                    }
                }
                if let Some(path) = b.finish() {
                    surface.set_fill(None);
                    surface.set_stroke(Some(pdf_stroke(*stroke)));
                    surface.draw_path(&path);
                }
            }
            CanvasItem::Text {
                at,
                text,
                size,
                bold,
                paint,
                align,
            } => {
                surface.set_stroke(None);
                let left = match align {
                    Align::Start => at.x,
                    Align::End => at.x - fonts.width(*bold, text, *size),
                };
                draw_text(
                    surface,
                    fonts,
                    *bold,
                    x + left,
                    y + at.y,
                    *size,
                    paint_color(*paint),
                    text,
                );
            }
        }
    }
    surface.pop();
    surface.set_stroke(None);
}

fn metadata(doc: &ReportDoc, ctx: &ReportContext) -> Metadata {
    let secs = ctx.now_ms / 1000;
    let days = i64::try_from(secs / 86_400).unwrap_or(0);
    let (y, mo, d) = crate::time::civil_from_days(days);
    let in_day = secs % 86_400;
    let date = DateTime::new(u16::try_from(y).unwrap_or(1970))
        .month(u8::try_from(mo).unwrap_or(1))
        .day(u8::try_from(d).unwrap_or(1))
        .hour(u8::try_from(in_day / 3600).unwrap_or(0))
        .minute(u8::try_from(in_day % 3600 / 60).unwrap_or(0))
        .second(u8::try_from(in_day % 60).unwrap_or(0));
    Metadata::new()
        .title(doc.title.clone())
        .creator("AegisTARA".to_owned())
        .producer("AegisTARA".to_owned())
        .authors(vec![ctx.user.clone()])
        .language(doc.language.clone())
        .creation_date(date)
}

/// The bookmarks: the sections, and in each what it consists of.
fn bookmarks(headings: &[(u8, String, usize, f32)]) -> Outline {
    let mut out = Outline::new();
    let mut section: Option<OutlineNode> = None;
    for (level, text, page, y) in headings {
        let place = XyzDestination::new(*page, Point::from_xy(MARGIN, *y));
        let node = OutlineNode::new(text.clone(), place);
        match (&mut section, level) {
            (_, 1) => {}
            (Some(section), 3..) => section.push_child(node),
            _ => {
                if let Some(done) = section.replace(node) {
                    out.push_child(done);
                }
            }
        }
    }
    if let Some(last) = section {
        out.push_child(last);
    }
    out
}

fn render(
    doc: &ReportDoc,
    ctx: &ReportContext,
    pages: &Pages,
    fonts: &mut Fonts,
) -> Result<Vec<u8>, PdfError> {
    let mut document = Document::new();
    document.set_metadata(metadata(doc, ctx));
    document.set_outline(bookmarks(&pages.headings));
    let total = pages.pages.len();
    let words = doc.words();
    for (n, items) in pages.pages.iter().enumerate() {
        let size = Size::from_wh(PAGE_W, PAGE_H).ok_or(PdfError::Font)?;
        let mut page = document.start_page_with(PageSettings::new(size));
        let mut surface = page.surface();
        for item in items {
            match item {
                Item::Shade { x, y, w, h } => {
                    rectangle(&mut surface, *x, *y, *w, *h, rgb::Color::new(233, 237, 240));
                }
                Item::Rule { x1, x2, y } => {
                    rectangle(
                        &mut surface,
                        *x1,
                        *y,
                        x2 - x1,
                        0.4,
                        rgb::Color::new(195, 203, 211),
                    );
                }
                Item::Diagram { x, y, w, h, list } => {
                    draw_diagram(&mut surface, fonts, (*x, *y, *w, *h), list);
                }
                Item::RasterImage { x, y, w, h, image } => {
                    if let Some(img_size) = Size::from_wh(*w, *h) {
                        surface.push_transform(&Transform::from_translate(*x, *y));
                        surface.draw_image(image.clone(), img_size);
                        surface.pop();
                    }
                }
                Item::Text { x, y, print, text } => {
                    let Print { size, look, ink: i } = *print;
                    let color = ink(i);
                    // There is no slanted face, so the upright one leans.
                    let lean = if look.italic { -0.2 } else { 0.0 };
                    surface.push_transform(&Transform::from_row(1.0, 0.0, lean, 1.0, *x, *y));
                    draw_text(&mut surface, fonts, look.bold, 0.0, 0.0, size, color, text);
                    surface.pop();
                    if look.struck {
                        let w = fonts.width(look.bold, text, size);
                        rectangle(&mut surface, *x, y - 0.3 * size, w, 0.6, color);
                    }
                }
            }
        }
        // Footer: the watermark on the left, "Page n of N" on the right.
        let foot_y = PAGE_H - MARGIN + 6.0;
        rectangle(
            &mut surface,
            MARGIN,
            foot_y - 12.0,
            CONTENT_W,
            0.4,
            rgb::Color::new(195, 203, 211),
        );
        draw_text(
            &mut surface,
            fonts,
            false,
            MARGIN,
            foot_y,
            7.5,
            ink(Ink::Grey),
            &doc.watermark,
        );
        let label = words.tr_with(
            "report-page-of",
            &[("n", &(n + 1).to_string()), ("total", &total.to_string())],
        );
        let w = fonts.width(false, &label, 7.5);
        draw_text(
            &mut surface,
            fonts,
            false,
            PAGE_W - MARGIN - w,
            foot_y,
            7.5,
            ink(Ink::Grey),
            &label,
        );
        surface.finish();
        page.finish();
    }
    document
        .finish()
        .map_err(|e| PdfError::Write(format!("{e:?}")))
}

/// The report as PDF bytes with every section and no filters. Time and
/// memory O(project size).
///
/// # Errors
///
/// [`PdfError`] if the font or the PDF library fails (neither depends on the
/// project).
pub fn report_pdf(ws: &Workspace, ctx: &ReportContext) -> Result<Vec<u8>, PdfError> {
    report_pdf_with_options(ws, ctx, &ReportOptions::default())
}

/// The report as PDF bytes for a profile (sections, filters, language,
/// branding). Time and memory O(project size).
///
/// # Errors
///
/// [`PdfError`] if the font or the PDF library fails.
pub fn report_pdf_with_options(
    ws: &Workspace,
    ctx: &ReportContext,
    opts: &ReportOptions,
) -> Result<Vec<u8>, PdfError> {
    render_pdf(&super::doc::report_doc_with_options(ws, ctx, opts), ctx)
}

pub(super) fn render_pdf(doc: &ReportDoc, ctx: &ReportContext) -> Result<Vec<u8>, PdfError> {
    let mut fonts = Fonts::new()?;
    let pages = layout(doc, &mut fonts);
    render(doc, ctx, &pages, &mut fonts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evidence_identity_reaches_pdf_layout_without_cover() {
        let ws = Workspace::empty(std::sync::Arc::new(
            aegis_model::Methodology::iso21434_r155().expect("builtin methodology"),
        ));
        let ctx = ReportContext {
            project: "Vehicle".into(),
            user: "Mira".into(),
            now_ms: 0,
            seq: 42,
            unsaved: false,
            community: false,
        };
        let mut opts = ReportOptions::default();
        opts.profile.sections.cover = false;
        let doc = super::super::doc::evidence_doc(
            &ws,
            &ctx,
            &opts,
            vec![vec!["Confirmed server sequence".into(), "42".into()]],
            &crate::i18n::english(),
        );
        let mut fonts = Fonts::new().expect("fonts load");
        let pages = layout(&doc, &mut fonts);
        let first = &pages.pages[0];
        for expected in ["Evidence identity", "Confirmed server sequence", "42"] {
            assert!(
                first.iter().any(|item| matches!(
                    item,
                    Item::Text { text, .. } if text == expected
                )),
                "missing PDF text: {expected}"
            );
        }
    }

    #[test]
    fn a_heading_goes_to_the_next_page_with_its_drawing() {
        let panel = super::super::doc::Panel {
            caption: "Drawing".into(),
            size: (300.0, super::super::doc::FIGURE_H),
            list: Arc::default(),
        };
        let mut blocks = vec![Block::Paragraph("Text".into(), Style::Normal); 20];
        blocks.push(Block::Heading(2, "Title".into()));
        blocks.push(Block::Figure(Figure {
            panels: vec![panel],
            omitted: 0,
        }));
        let doc = ReportDoc {
            title: String::new(),
            watermark: String::new(),
            language: "en".into(),
            blocks,
        };
        let pages = layout(&doc, &mut Fonts::new().expect("fonts load"));
        let on = |wanted: &str| {
            pages.pages.iter().position(|page| {
                page.iter()
                    .any(|i| matches!(i, Item::Text { text, .. } if text == wanted))
            })
        };
        assert_eq!((on("Title"), on("Drawing")), (Some(1), Some(1)));
    }

    #[test]
    fn the_cjk_fallback_maps_japanese_without_a_question_mark() {
        let mut fonts = Fonts::new().expect("fonts load");
        // Japanese glyphs come from the CJK face, not a `?` (L10N-04).
        for c in ['日', '本', '語', 'レ', 'ポ', 'ー', 'ト'] {
            let (cjk, gid, _) = fonts.glyph(false, c);
            assert!(cjk, "{c} should use the CJK face");
            assert_ne!(gid, 0, "{c} should map to a real glyph");
        }
        // Latin still comes from Inter.
        let (cjk, gid, _) = fonts.glyph(false, 'A');
        assert!(!cjk);
        assert_ne!(gid, 0);
        // The width of a mixed run is the sum of both faces.
        let mixed = fonts.width(false, "A日", 10.0);
        let a = fonts.width(false, "A", 10.0);
        let hi = fonts.width(false, "日", 10.0);
        assert!((mixed - (a + hi)).abs() < 0.001, "{mixed} vs {a}+{hi}");
    }
}
