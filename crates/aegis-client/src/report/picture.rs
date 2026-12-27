//! Pictures for the PDF and Word reports (job 073, SEC-20): checked PNG and
//! JPEG bytes as they are, SVG drawn to PNG.
//!
//! A figure can come from another person's project, so nothing in here may
//! fail the export, read a file or use the network: a picture that cannot be
//! drawn is `None`, and the report prints its caption alone.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

use krilla::image::Image as PdfImage;
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{self, fontdb};

use super::pdf::{BOLD, CJK, REGULAR};

/// Pictures with more pixels than this are not drawn: a few bytes of PNG can
/// claim billions of pixels. A 48 megapixel photo passes.
const MAX_PIXELS: u64 = 64_000_000;
/// Longest side of a drawn SVG in pixels.
const SVG_SIDE: f32 = 2048.0;
/// The most elements of one SVG with every copy written out, see
/// [`written_out`].
const MAX_SVG_ELEMENTS: u32 = 500_000;
/// How deep elements and references may be nested in an SVG.
const MAX_SVG_DEPTH: usize = 256;
/// The most drawing steps for one SVG, see [`affordable`].
const MAX_SVG_STEPS: usize = 200_000;

/// A picture ready to embed.
pub(super) struct Picture {
    /// PNG or JPEG bytes.
    pub bytes: Vec<u8>,
    /// `image/png` or `image/jpeg`.
    pub media_type: &'static str,
    /// The same picture for the PDF writer.
    pub image: PdfImage,
    /// Natural size in points, at 96 pixels per inch.
    pub size: (f32, f32),
}

/// Whether a picture of this size is drawn.
fn drawable((w, h): (u32, u32)) -> bool {
    w > 0 && h > 0 && u64::from(w) * u64::from(h) <= MAX_PIXELS
}

/// The size in the header of a PNG, which has to be its first chunk.
fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let header = bytes.get(12..24)?.strip_prefix(b"IHDR")?;
    let (w, h) = header.split_first_chunk::<4>()?;
    let h = h.first_chunk::<4>()?;
    Some((u32::from_be_bytes(*w), u32::from_be_bytes(*h)))
}

impl Picture {
    fn new(
        bytes: Vec<u8>,
        media_type: &'static str,
        points: Option<(f32, f32)>,
    ) -> Option<Picture> {
        let data: krilla::Data = Arc::new(bytes.clone()).into();
        let image = match media_type {
            "image/png" => PdfImage::from_png(data, true),
            _ => PdfImage::from_jpeg(data, true),
        }
        .ok()?;
        let (w, h) = image.size();
        if !drawable((w, h)) {
            return None;
        }
        #[allow(clippy::cast_precision_loss)]
        let size = points.unwrap_or((w as f32 * 0.75, h as f32 * 0.75));
        Some(Picture {
            bytes,
            media_type,
            image,
            size,
        })
    }

    /// Reads a logo or a figure. The bytes decide what it is, not the name
    /// somebody gave it. O(pixels).
    pub fn read(bytes: &[u8]) -> Option<Picture> {
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            // Before anything is decoded: the decoder takes memory for the
            // size the header claims, and asking for too much ends the app.
            if !png_size(bytes).is_some_and(drawable) {
                return None;
            }
            let picture = Picture::new(bytes.to_vec(), "image/png", None)?;
            // The PDF writer decodes at the very end and a damaged picture
            // would lose the whole report, so decode it here once.
            Pixmap::decode_png(bytes).ok()?;
            return Some(picture);
        }
        if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
            return Picture::new(bytes.to_vec(), "image/jpeg", None);
        }
        Picture::draw_svg(std::str::from_utf8(bytes).ok()?)
    }

    /// Draws an SVG on white with the report's own fonts.
    pub fn draw_svg(svg: &str) -> Option<Picture> {
        let options = usvg::Options {
            font_family: "Inter".to_owned(),
            fontdb: Arc::clone(&FONTS),
            // Never a file or an address, and no picture inside the picture.
            image_href_resolver: usvg::ImageHrefResolver {
                resolve_data: Box::new(|_, _, _| None),
                resolve_string: Box::new(|_, _| None),
            },
            ..usvg::Options::default()
        };
        let xml = roxmltree::ParsingOptions {
            allow_dtd: true, // drawing programs write one; entities are limited
            nodes_limit: MAX_SVG_ELEMENTS,
            ..roxmltree::ParsingOptions::default()
        };
        let xml = roxmltree::Document::parse_with_options(svg, xml).ok()?;
        if written_out(&xml) > u64::from(MAX_SVG_ELEMENTS) {
            return None;
        }
        let tree = usvg::Tree::from_xmltree(&xml, &options).ok()?;
        if !affordable(tree.root(), &mut { MAX_SVG_STEPS }) {
            return None;
        }
        let (w, h) = (tree.size().width(), tree.size().height());
        let scale = (SVG_SIDE / w.max(h)).min(4.0);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let side = |v: f32| (v * scale).ceil().max(1.0) as u32;
        let mut pixels = Pixmap::new(side(w), side(h))?;
        pixels.fill(resvg::tiny_skia::Color::WHITE);
        resvg::render(
            &tree,
            Transform::from_scale(scale, scale),
            &mut pixels.as_mut(),
        );
        let png = pixels.encode_png().ok()?;
        Picture::new(png, "image/png", Some((w * 0.75, h * 0.75)))
    }

    /// Width and height in points that fit into `max` with the proportions
    /// kept.
    pub fn fit(&self, max: (f32, f32)) -> (f32, f32) {
        let (w, h) = self.size;
        let scale = (max.0 / w).min(max.1 / h).min(1.0);
        (w * scale, h * scale)
    }
}

/// The `#name` references in a list of CSS declarations, and whether each one
/// is a marker.
fn references(css: &str) -> impl Iterator<Item = (bool, &str)> {
    css.split([';', '{', '}']).flat_map(|declaration| {
        let marker = declaration.trim_start().starts_with("marker");
        let names = declaration.split("url(").skip(1).filter_map(|rest| {
            let name = rest
                .trim_start_matches([' ', '"', '\''])
                .strip_prefix('#')?;
            Some(name.split([')', '"', '\'', ' ']).next().unwrap_or(name))
        });
        names.map(move |name| (marker, name))
    })
}

/// How many elements the drawing has once every `use`, mask, clip path,
/// pattern and marker is written out where it is used. A few kilobytes that
/// refer to each other ten times on ten levels mean ten billion elements, and
/// the SVG library writes them all out. A reference to itself counts as
/// endless. O(elements and references).
fn written_out(xml: &roxmltree::Document<'_>) -> u64 {
    /// The elements and the path points of a node, both written out.
    type Size = (u64, u64);
    struct Count<'a, 'i> {
        named: HashMap<&'a str, roxmltree::Node<'a, 'i>>,
        /// References in style sheets; they may apply to any element.
        everywhere: Vec<(bool, &'a str)>,
        known: HashMap<roxmltree::NodeId, Size>,
    }
    impl<'a, 'i> Count<'a, 'i> {
        fn size(&mut self, node: roxmltree::Node<'a, 'i>, depth: usize) -> Size {
            const ENDLESS: Size = (u64::MAX, u64::MAX);
            if let Some(size) = self.known.get(&node.id()) {
                return *size;
            }
            if depth > MAX_SVG_DEPTH {
                return ENDLESS;
            }
            self.known.insert(node.id(), ENDLESS);
            let (mut elements, mut points) = (1u64, 0u64);
            let mut found = self.everywhere.clone();
            for a in node.attributes() {
                match a.name() {
                    "d" | "points" => points += a.value().len() as u64 / 2,
                    "href" => found.extend(a.value().trim().strip_prefix('#').map(|n| (false, n))),
                    "style" => found.extend(references(a.value())),
                    name => {
                        let marker = name.starts_with("marker");
                        found.extend(references(a.value()).map(|(_, n)| (marker, n)));
                    }
                }
            }
            for child in node.children().filter(roxmltree::Node::is_element) {
                let size = self.size(child, depth + 1);
                elements = elements.saturating_add(size.0);
                points = points.saturating_add(size.1);
            }
            for (marker, name) in found {
                let Some(target) = self.named.get(name).copied() else {
                    continue;
                };
                let size = self.size(target, depth + 1);
                // A marker is drawn at every point of every path inside.
                let times = if marker { points.max(1) } else { 1 };
                elements = elements.saturating_add(size.0.saturating_mul(times));
                points = points.saturating_add(size.1.saturating_mul(times));
            }
            self.known.insert(node.id(), (elements, points));
            (elements, points)
        }
    }
    let mut count = Count {
        named: xml
            .descendants()
            .filter_map(|n| Some((n.attribute("id")?, n)))
            .collect(),
        everywhere: Vec::new(),
        known: HashMap::new(),
    };
    let styles = xml.descendants().filter(|n| n.tag_name().name() == "style");
    count.everywhere = styles
        .flat_map(|n| references(n.text().unwrap_or("")))
        .collect();
    count.size(xml.root_element(), 0).0
}

/// Whether drawing `group` stays within `left` steps. An element is one step,
/// a layer (opacity, mask, clip path) 500. A small SVG can ask for hours of
/// work with masks and patterns that use each other. O(steps).
fn affordable(group: &usvg::Group, left: &mut usize) -> bool {
    let steps = 1 + if group.should_isolate() { 500 } else { 0 };
    let Some(rest) = left.checked_sub(steps) else {
        return false;
    };
    *left = rest;
    group.children().iter().all(|node| {
        let mut ok = match node {
            usvg::Node::Group(inner) => affordable(inner, left),
            _ => left.checked_sub(1).map(|rest| *left = rest).is_some(),
        };
        node.subroots(|root| ok = ok && affordable(root, left));
        ok
    })
}

/// The fonts of the report and nothing else, so a report looks the same on
/// every computer.
static FONTS: LazyLock<Arc<fontdb::Database>> = LazyLock::new(|| {
    let mut db = fontdb::Database::new();
    for font in [REGULAR, BOLD, CJK] {
        db.load_font_source(fontdb::Source::Binary(Arc::new(font)));
    }
    db.set_serif_family("Inter");
    db.set_sans_serif_family("Inter");
    db.set_cursive_family("Inter");
    db.set_fantasy_family("Inter");
    db.set_monospace_family("Inter");
    Arc::new(db)
});
