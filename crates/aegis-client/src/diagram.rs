//! Built-in Mermaid-style sketch diagrams for the item specification
//! (252-sketch): a small flowchart subset parsed from text, laid out in
//! layers, and rendered onto the workbench canvas or to SVG — no external
//! diagram service or new dependency.
//!
//! Supported syntax: `graph`/`flowchart` with direction `TD`/`BT`/`LR`/`RL`,
//! node statements (`id`, `id[label]`, `id(label)`, `id>label]`), edges
//! (`-->`, `-.->`, `==>`, `-->|label|`, `-- label -->`, chains `A --> B --> C`)
//! and `subgraph id [title] … end` clusters. Comment lines start with `%%`;
//! styling directives (`classDef`, `style`, `click`, …) are ignored.

use std::collections::{HashMap, HashSet};

use aegis_canvas::{Align, DisplayList, Item, Paint, Point, Rect, Size, Stroke};
use aegis_model::{AttrValue, ElementId, ElementKind, ElementRef, Project};

use crate::commands::Edit;
use crate::i18n::Catalog;
use crate::phrase::Phrase;

/// The `document-id` of the related document that stores the item sketch.
pub const ITEM_DIAGRAM_DOC_ID: &str = "item-diagram";

/// The layout direction of the sketch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// Top down (Mermaid `TD`).
    Td,
    /// Bottom up (`BT`).
    Bt,
    /// Left right (`LR`).
    Lr,
    /// Right left (`RL`).
    Rl,
}

/// One node of the sketch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiagramNode {
    /// The Mermaid id.
    pub id: String,
    /// The label shown in the box.
    pub label: String,
}

/// The line style of one edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeStyle {
    /// `-->`
    Solid,
    /// `-.->`
    Dotted,
    /// `==>`
    Thick,
}

/// One directed edge of the sketch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiagramEdge {
    /// Index into [`Diagram::nodes`] of the source.
    pub from: usize,
    /// Index into [`Diagram::nodes`] of the target.
    pub to: usize,
    /// The edge label, if any.
    pub label: Option<String>,
    /// The line style.
    pub style: EdgeStyle,
}

/// One `subgraph` cluster.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cluster {
    /// The subgraph id.
    pub id: String,
    /// The title shown above the box.
    pub title: String,
    /// Indices into [`Diagram::nodes`] of the members.
    pub members: Vec<usize>,
}

/// A parsed sketch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagram {
    /// The layout direction.
    pub direction: Direction,
    /// The nodes, in first-seen order.
    pub nodes: Vec<DiagramNode>,
    /// The edges.
    pub edges: Vec<DiagramEdge>,
    /// The clusters.
    pub clusters: Vec<Cluster>,
}

const NODE_H: f32 = 40.0;
const GAP_X: f32 = 70.0;
const GAP_Y: f32 = 46.0;
const PAD: f32 = 24.0;

/// A mistake on the 1-based `line`. The text of the line stays out of the
/// message: it holds names of the project (rule R6).
fn on_line(id: &'static str, line: usize) -> Phrase {
    Phrase::new(id).with("line", line)
}

/// Parses `src` as a Mermaid flowchart subset.
///
/// # Errors
///
/// Returns the 1-based line number and a short reason for malformed input.
pub fn parse_mermaid(src: &str) -> Result<Diagram, Phrase> {
    let mut direction = Direction::Td;
    let mut ctx = ParseCtx::default();

    let mut first = true;
    for (lineno, raw) in src.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with("%%") {
            continue;
        }
        if first {
            first = false;
            let mut parts = line.split_whitespace();
            let kw = parts.next().unwrap_or("");
            if kw == "graph" || kw == "flowchart" {
                let dir = parts.next().unwrap_or("TD").to_ascii_uppercase();
                direction = match dir.as_str() {
                    "TD" | "TB" => Direction::Td,
                    "BT" => Direction::Bt,
                    "LR" => Direction::Lr,
                    "RL" => Direction::Rl,
                    other => {
                        return Err(
                            on_line("diagram-error-direction", lineno + 1).with("word", other)
                        );
                    }
                };
                continue;
            }
            // No header: treat every line as a statement.
            first = false;
        }
        if let Some(rest) = line.strip_prefix("subgraph") {
            let rest = rest.trim();
            let (id, title) = split_node_shape(rest);
            let ci = ctx.clusters.len();
            ctx.clusters.push(Cluster {
                id: id.clone(),
                title: title.unwrap_or(id),
                members: Vec::new(),
            });
            ctx.cluster_stack.push(ci);
            continue;
        }
        if line == "end" {
            if ctx.cluster_stack.pop().is_none() {
                return Err(on_line("diagram-error-end", lineno + 1));
            }
            continue;
        }
        if is_ignored_directive(line) {
            continue;
        }
        // Split on `;` into statements.
        for stmt in line.split(';') {
            let stmt = stmt.trim();
            if stmt.is_empty() {
                continue;
            }
            ctx.parse_statement(stmt, lineno + 1)?;
        }
    }
    Ok(Diagram {
        direction,
        nodes: ctx.nodes,
        edges: ctx.edges,
        clusters: ctx.clusters,
    })
}

/// Mutable parse state shared by the statement parser.
#[derive(Default)]
struct ParseCtx {
    nodes: Vec<DiagramNode>,
    index: HashMap<String, usize>,
    edges: Vec<DiagramEdge>,
    clusters: Vec<Cluster>,
    cluster_stack: Vec<usize>,
}

impl ParseCtx {
    fn add_node(&mut self, id: &str, label: Option<String>) -> usize {
        if let Some(&i) = self.index.get(id) {
            if let Some(label) = label {
                self.nodes[i].label = label;
            }
            i
        } else {
            let i = self.nodes.len();
            self.nodes.push(DiagramNode {
                id: id.to_owned(),
                label: label.unwrap_or_else(|| id.to_owned()),
            });
            self.index.insert(id.to_owned(), i);
            i
        }
    }

    /// Parses one statement: either a node definition or an edge chain
    /// (`node (op label? node)*`).
    fn parse_statement(&mut self, stmt: &str, lineno: usize) -> Result<(), Phrase> {
        fn read_node(
            ctx: &mut ParseCtx,
            stmt: &str,
            pos: usize,
            lineno: usize,
        ) -> Result<(usize, usize), Phrase> {
            let rest = &stmt[pos..];
            let node_end = rest.find(['-', '=', '|']).unwrap_or(rest.len());
            let (id, label) = split_node_shape(rest[..node_end].trim());
            if id.is_empty() {
                return Err(on_line("diagram-error-node", lineno));
            }
            let i = ctx.add_node(&id, label);
            if let Some(&ci) = ctx.cluster_stack.last()
                && !ctx.clusters[ci].members.contains(&i)
            {
                ctx.clusters[ci].members.push(i);
            }
            Ok((i, pos + node_end))
        }

        let (first, mut pos) = read_node(self, stmt, 0, lineno)?;
        let mut current = first;
        loop {
            let rest = stmt[pos..].trim_start();
            if rest.is_empty() {
                break;
            }
            let (op, style, label) = parse_edge_op(rest, lineno)?;
            pos += stmt[pos..].len() - rest.len() + op;
            let (next, end) = read_node(self, stmt, pos, lineno)?;
            self.edges.push(DiagramEdge {
                from: current,
                to: next,
                label,
                style,
            });
            current = next;
            pos = end;
        }
        Ok(())
    }
}

/// Directives that carry no layout meaning for the sketch.
fn is_ignored_directive(line: &str) -> bool {
    [
        "classDef",
        "class",
        "style",
        "click",
        "linkStyle",
        "direction",
        "accTitle",
        "accDescr",
        "title",
    ]
    .iter()
    .any(|kw| line == *kw || line.starts_with(&format!("{kw} ")))
}

/// Splits `id[label]` / `id(label)` / `id>label]` into `(id, Some(label))`,
/// or `(id, None)` for a bare id. Quotes around the label are stripped.
fn split_node_shape(s: &str) -> (String, Option<String>) {
    let s = s.trim();
    for (open, close) in [('[', ']'), ('(', ')'), ('>', ']')] {
        if let Some(open_at) = s.find(open) {
            let id = s[..open_at].trim().to_owned();
            let rest = &s[open_at + 1..];
            if let Some(close_at) = rest.rfind(close) {
                let label = rest[..close_at].trim().trim_matches('"').to_owned();
                return (id, Some(label));
            }
        }
    }
    (s.to_owned(), None)
}

/// Parses the edge operator at the start of `s`: `-->|label|`, `-- label -->`,
/// `-.->`, `-. label .->`, `==>`, `== label ==>`. Returns (consumed length, style, label).
fn parse_edge_op(s: &str, lineno: usize) -> Result<(usize, EdgeStyle, Option<String>), Phrase> {
    let s = s.trim_start();
    let (style, op_len) = if s.starts_with("-.->") {
        (EdgeStyle::Dotted, 4)
    } else if s.starts_with("==>") {
        (EdgeStyle::Thick, 3)
    } else if s.starts_with("-->") {
        (EdgeStyle::Solid, 3)
    } else if s.starts_with("--") {
        (EdgeStyle::Solid, 2)
    } else {
        return Err(on_line("diagram-error-edge", lineno));
    };
    let rest = &s[op_len..];
    // `-->|label|`
    if let Some(r) = rest.strip_prefix('|')
        && let Some(end) = r.find('|')
    {
        return Ok((
            op_len + 1 + end + 1,
            style,
            Some(r[..end].trim().to_owned()),
        ));
    }
    // `-- label -->` / `-. label .->` / `== label ==>`
    let trimmed = rest.trim_start();
    let gap = rest.len() - trimmed.len();
    let closer = match style {
        EdgeStyle::Solid => "-->",
        EdgeStyle::Dotted => ".->",
        EdgeStyle::Thick => "==>",
    };
    if let Some(without) = trimmed.strip_suffix(closer) {
        let label = without.trim().trim_end_matches('.').trim().to_string();
        return Ok((
            op_len + gap + without.len() + closer.len(),
            style,
            if label.is_empty() { None } else { Some(label) },
        ));
    }
    Ok((op_len, style, None))
}

/// The laid-out position of every node.
#[derive(Clone, Debug)]
struct Layout {
    /// Center position of each node.
    centers: Vec<Point>,
    /// Size of each node box.
    sizes: Vec<Size>,
    /// Total extent.
    size: Size,
}

/// Lays out `d` in layers (longest-path layering, one barycenter sweep).
fn layout(d: &Diagram) -> Layout {
    let n = d.nodes.len();
    let mut layer = vec![0usize; n];
    if n > 0 {
        // Longest path from any source, with cycle tolerance (relax n times).
        for _ in 0..n {
            let mut changed = false;
            for e in &d.edges {
                if layer[e.to] < layer[e.from] + 1 {
                    layer[e.to] = layer[e.from] + 1;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
    }
    // Direction BT/RL flip the axis at the end.
    let vertical = matches!(d.direction, Direction::Td | Direction::Bt);
    let mut order: Vec<Vec<usize>> = Vec::new();
    for (i, &l) in layer.iter().enumerate() {
        if order.len() <= l {
            order.resize(l + 1, Vec::new());
        }
        order[l].push(i);
    }
    // One barycenter sweep to reduce crossings.
    {
        let mut new_order = order.clone();
        for li in 1..order.len() {
            let mut keyed: Vec<(f32, usize)> = order[li]
                .iter()
                .map(|&i| {
                    let avg = d
                        .edges
                        .iter()
                        .filter(|e| e.to == i && layer[e.from] == li - 1)
                        .map(|e| {
                            order[li - 1].iter().position(|&x| x == e.from).unwrap_or(0) as f32
                        })
                        .collect::<Vec<_>>();
                    let key = if avg.is_empty() {
                        order[li].iter().position(|&x| x == i).unwrap_or(0) as f32
                    } else {
                        avg.iter().sum::<f32>() / avg.len() as f32
                    };
                    (key, i)
                })
                .collect();
            keyed.sort_by(|a, b| {
                a.0.partial_cmp(&b.0)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then(a.1.cmp(&b.1))
            });
            new_order[li] = keyed.into_iter().map(|(_, i)| i).collect();
        }
        order = new_order;
    }

    let sizes: Vec<Size> = d
        .nodes
        .iter()
        .map(|node| {
            let chars = node.label.chars().count().max(1) as f32;
            Size {
                w: (chars * 7.2 + 28.0).clamp(90.0, 260.0),
                h: NODE_H,
            }
        })
        .collect();

    let mut centers = vec![Point { x: 0.0, y: 0.0 }; n];
    // Layer extents along the main axis.
    let layer_main: Vec<f32> = order
        .iter()
        .map(|layer_nodes| layer_nodes.iter().map(|&i| sizes[i].w).fold(0.0, f32::max))
        .collect();
    let mut main_pos = PAD;
    let mut main_offsets = Vec::new();
    for w in &layer_main {
        main_offsets.push(main_pos + w / 2.0);
        main_pos += w + GAP_X;
    }
    let total_main = main_pos - GAP_X + PAD;
    // Cross-axis: stack nodes in each layer, center the tallest layer.
    let layer_cross: Vec<f32> = order
        .iter()
        .map(|layer_nodes| layer_nodes.iter().map(|&i| sizes[i].h + GAP_Y).sum::<f32>() - GAP_Y)
        .collect();
    let max_cross = layer_cross.iter().fold(0.0f32, |a, &b| a.max(b));
    for (li, layer_nodes) in order.iter().enumerate() {
        let cross_total = layer_cross[li];
        let mut cross = PAD + (max_cross - cross_total) / 2.0;
        for &i in layer_nodes {
            centers[i] = if vertical {
                Point {
                    x: main_offsets[li],
                    y: cross + sizes[i].h / 2.0,
                }
            } else {
                Point {
                    x: cross + sizes[i].h / 2.0,
                    y: main_offsets[li],
                }
            };
            cross += sizes[i].h + GAP_Y;
        }
    }
    // BT / RL flip the main axis.
    if matches!(d.direction, Direction::Bt | Direction::Rl) {
        for c in &mut centers {
            if vertical {
                c.y = total_main + 2.0 * PAD - c.y;
            } else {
                c.x = max_cross + 2.0 * PAD - c.x;
            }
        }
    }
    let size = if vertical {
        Size {
            w: max_cross + 2.0 * PAD,
            h: total_main + 2.0 * PAD,
        }
    } else {
        Size {
            w: total_main + 2.0 * PAD,
            h: max_cross + 2.0 * PAD,
        }
    };
    Layout {
        centers,
        sizes,
        size,
    }
}

/// Builds the canvas display list and total size for `d`.
#[must_use]
pub fn to_display_list(d: &Diagram) -> (DisplayList, Size) {
    let lay = layout(d);
    let mut items = Vec::new();
    // Clusters behind everything.
    for c in &d.clusters {
        if c.members.is_empty() {
            continue;
        }
        let mut min = Point {
            x: f32::MAX,
            y: f32::MAX,
        };
        let mut max = Point {
            x: f32::MIN,
            y: f32::MIN,
        };
        for &i in &c.members {
            let c = lay.centers[i];
            let s = lay.sizes[i];
            min.x = min.x.min(c.x - s.w / 2.0);
            min.y = min.y.min(c.y - s.h / 2.0);
            max.x = max.x.max(c.x + s.w / 2.0);
            max.y = max.y.max(c.y + s.h / 2.0);
        }
        let rect = Rect::new(
            min.x - PAD,
            min.y - PAD - 14.0,
            max.x - min.x + 2.0 * PAD,
            max.y - min.y + 2.0 * PAD + 14.0,
        );
        items.push(Item::Rect {
            rect,
            fill: Some(Paint::Wash),
            stroke: Some(Stroke::dashed(Paint::Rule, 1.0)),
            radius: 8.0,
            node: None,
        });
        items.push(Item::Text {
            at: Point {
                x: rect.origin.x + 10.0,
                y: rect.origin.y + 16.0,
            },
            text: c.title.clone(),
            size: 12.0,
            bold: true,
            paint: Paint::Graphite,
            align: Align::Start,
        });
    }
    // Edges under the nodes.
    for e in &d.edges {
        let a = lay.centers[e.from];
        let b = lay.centers[e.to];
        let (sa, sb) = (lay.sizes[e.from], lay.sizes[e.to]);
        let vertical = matches!(d.direction, Direction::Td | Direction::Bt);
        let (from, to) = if vertical {
            (
                Point {
                    x: a.x,
                    y: a.y + sa.h / 2.0,
                },
                Point {
                    x: b.x,
                    y: b.y - sb.h / 2.0,
                },
            )
        } else {
            (
                Point {
                    x: a.x + sa.w / 2.0,
                    y: a.y,
                },
                Point {
                    x: b.x - sb.w / 2.0,
                    y: b.y,
                },
            )
        };
        let bend = if vertical {
            (to.y - from.y).abs().max(30.0) / 2.0
        } else {
            (to.x - from.x).abs().max(30.0) / 2.0
        };
        let (c1, c2) = if vertical {
            (
                Point {
                    x: from.x,
                    y: from.y + bend,
                },
                Point {
                    x: to.x,
                    y: to.y - bend,
                },
            )
        } else {
            (
                Point {
                    x: from.x + bend,
                    y: from.y,
                },
                Point {
                    x: to.x - bend,
                    y: to.y,
                },
            )
        };
        let stroke = match e.style {
            EdgeStyle::Solid => Stroke::solid(Paint::Graphite, 1.5),
            EdgeStyle::Dotted => Stroke::dashed(Paint::Graphite, 1.5),
            EdgeStyle::Thick => Stroke::solid(Paint::Ink, 3.0),
        };
        items.push(Item::Curve {
            from,
            c1,
            c2,
            to,
            stroke,
        });
        // Arrowhead: two short segments at the target end.
        let dir = Point {
            x: to.x - c2.x,
            y: to.y - c2.y,
        };
        let len = (dir.x * dir.x + dir.y * dir.y).sqrt().max(1.0);
        let (ux, uy) = (dir.x / len, dir.y / len);
        let wing = 9.0;
        for sign in [-1.0, 1.0] {
            items.push(Item::Polyline {
                points: vec![
                    to,
                    Point {
                        x: to.x - ux * wing - uy * wing * sign * 0.5,
                        y: to.y - uy * wing + ux * wing * sign * 0.5,
                    },
                ],
                stroke: Stroke::solid(Paint::Graphite, 1.5),
            });
        }
        if let Some(label) = &e.label {
            let mid = Point {
                x: (from.x + to.x) / 2.0,
                y: (from.y + to.y) / 2.0 - 6.0,
            };
            let w = label.chars().count() as f32 * 6.0;
            items.push(Item::Text {
                at: Point {
                    x: mid.x - w / 2.0,
                    y: mid.y,
                },
                text: label.clone(),
                size: 11.0,
                bold: false,
                paint: Paint::Graphite,
                align: Align::Start,
            });
        }
    }
    // Nodes on top.
    for (i, node) in d.nodes.iter().enumerate() {
        let c = lay.centers[i];
        let s = lay.sizes[i];
        items.push(Item::Rect {
            rect: Rect::new(c.x - s.w / 2.0, c.y - s.h / 2.0, s.w, s.h),
            fill: Some(Paint::Panel),
            stroke: Some(Stroke::solid(Paint::Rule, 1.0)),
            radius: 6.0,
            node: Some(i as u32),
        });
        let w = node.label.chars().count() as f32 * 7.2;
        items.push(Item::Text {
            at: Point {
                x: c.x - w / 2.0,
                y: c.y + 4.0,
            },
            text: node.label.clone(),
            size: 12.0,
            bold: false,
            paint: Paint::Ink,
            align: Align::Start,
        });
    }
    (DisplayList { items }, lay.size)
}

/// Renders `d` to a standalone SVG string (light theme), for tests/export.
#[must_use]
pub fn to_svg(d: &Diagram) -> String {
    let (list, size) = to_display_list(d);
    aegis_canvas::svg::to_svg(&list, size, &aegis_canvas::SvgOptions::light())
}

/// The related-document element holding the item sketch, if it exists.
#[must_use]
pub fn item_diagram_element(p: &Project) -> Option<ElementId> {
    p.elements(ElementKind::Document)
        .find(|(_, e)| {
            matches!(
                e.attribute("document-id"),
                Some(AttrValue::Text(t)) if t.as_ref() == ITEM_DIAGRAM_DOC_ID
            )
        })
        .map(|(id, _)| id)
}

/// The current item sketch source, empty when there is none yet.
#[must_use]
pub fn item_diagram_source(p: &Project) -> String {
    item_diagram_element(p)
        .and_then(|id| p.description(ElementRef::Element(id)))
        .unwrap_or_default()
        .to_owned()
}

/// The edits that store `text` as the item sketch, creating the backing
/// document row first when it does not exist yet. Apply them in order:
/// [`Edit::Batch`] would validate every edit against the pre-edit project.
#[must_use]
pub fn set_item_diagram_edits(p: &Project, text: &str, words: &Catalog) -> Vec<Edit> {
    let trimmed = text.trim();
    match item_diagram_element(p) {
        Some(id) => vec![Edit::SetDescription {
            target: ElementRef::Element(id),
            text: trimmed.to_owned(),
        }],
        None => {
            let id = ElementId::new_v7();
            vec![
                Edit::AddProjectListRow {
                    list: crate::pages::ProjectListKind::Documents,
                    id,
                    name: words.tr("item-sketch-name"),
                },
                Edit::SetProjectListField {
                    list: crate::pages::ProjectListKind::Documents,
                    id,
                    field: crate::commands::ProjectListField::DocumentId,
                    text: ITEM_DIAGRAM_DOC_ID.to_owned(),
                },
                Edit::SetDescription {
                    target: ElementRef::Element(id),
                    text: trimmed.to_owned(),
                },
            ]
        }
    }
}

/// Node ids seen in `src`, used by tests and the editor's live preview.
#[must_use]
pub fn parse_node_ids(src: &str) -> HashSet<String> {
    parse_mermaid(src)
        .map(|d| d.nodes.iter().map(|n| n.id.clone()).collect())
        .unwrap_or_default()
}
