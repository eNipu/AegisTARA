//! The traceability graph (TRC-05): boxes in columns, linked left to right,
//! with the chain through one box highlighted.

use crate::display::{Align, DisplayList, Item};
use crate::geometry::{Point, Rect, Size};
use crate::index::SpatialIndex;
use crate::style::{Paint, Stroke};
use crate::text::{chars_that_fit, wrap};

/// The measures of the drawing, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GraphConfig {
    /// Box width.
    pub box_w: f32,
    /// Box height.
    pub box_h: f32,
    /// Space between columns, where the links run.
    pub gap_x: f32,
    /// Space between boxes of a column.
    pub gap_y: f32,
    /// Text size.
    pub font: f32,
}

impl Default for GraphConfig {
    fn default() -> Self {
        Self {
            box_w: 160.0,
            box_h: 36.0,
            gap_x: 48.0,
            gap_y: 8.0,
            font: 12.0,
        }
    }
}

/// A laid out graph. Boxes are named by their position in the input.
#[derive(Debug)]
pub struct TraceGraph {
    config: GraphConfig,
    titles: Vec<String>,
    labels: Vec<String>,
    rects: Vec<Rect>,
    links: Vec<(u32, u32)>,
    index: SpatialIndex,
    size: Size,
}

impl TraceGraph {
    /// Lays out `boxes` (column number and label, top to bottom in input
    /// order) under the column `titles`. A link goes from a box to one in a
    /// later column; links that name no box or go backwards are dropped, and
    /// so are boxes of a column without a title (they keep their number).
    ///
    /// Time O(n log n) in boxes plus O(links).
    #[must_use]
    pub fn new(
        titles: Vec<String>,
        boxes: Vec<(usize, String)>,
        links: Vec<(u32, u32)>,
        config: GraphConfig,
    ) -> Self {
        let step_x = config.box_w + config.gap_x;
        let step_y = config.box_h + config.gap_y;
        let header = config.font + config.gap_y * 2.0;
        let mut filled = vec![0_usize; titles.len()];
        let mut rects = Vec::with_capacity(boxes.len());
        let mut labels = Vec::with_capacity(boxes.len());
        let columns: Vec<usize> = boxes.iter().map(|(column, _)| *column).collect();
        for (column, label) in boxes {
            let rect = match filled.get_mut(column) {
                Some(row) => {
                    let at = Rect {
                        origin: Point {
                            x: column as f32 * step_x,
                            y: header + *row as f32 * step_y,
                        },
                        size: Size::new(config.box_w, config.box_h),
                    };
                    *row += 1;
                    at
                }
                None => Rect {
                    origin: Point { x: 0.0, y: 0.0 },
                    size: Size::new(0.0, 0.0),
                },
            };
            rects.push(rect);
            labels.push(label);
        }
        let column_of = |n: u32| {
            columns
                .get(n as usize)
                .copied()
                .filter(|&c| c < titles.len())
        };
        let links = links
            .into_iter()
            .filter(|&(a, b)| matches!((column_of(a), column_of(b)), (Some(a), Some(b)) if a < b))
            .collect();
        let index = SpatialIndex::bulk_load(
            rects
                .iter()
                .enumerate()
                .filter(|(_, r)| r.size.w > 0.0)
                .map(|(i, r)| (i as u32, *r)),
        );
        let rows = filled.into_iter().max().unwrap_or(0);
        let size = Size::new(
            (titles.len() as f32 * step_x - config.gap_x).max(0.0),
            header + rows as f32 * step_y,
        );
        Self {
            config,
            titles,
            labels,
            rects,
            links,
            index,
            size,
        }
    }

    /// The extent of the drawing.
    #[must_use]
    pub fn size(&self) -> Size {
        self.size
    }

    /// The box at `p`. Time O(log n).
    #[must_use]
    pub fn hit(&self, p: Point) -> Option<u32> {
        self.index.at_point(p).first().copied()
    }

    /// Which boxes are on the chain through `selected`: itself, everything it
    /// leads to and everything that leads to it. Time O(boxes + links).
    #[must_use]
    pub fn chain(&self, selected: u32) -> Vec<bool> {
        let n = self.rects.len();
        let (mut forward, mut back) = (vec![Vec::new(); n], vec![Vec::new(); n]);
        for &(a, b) in &self.links {
            forward[a as usize].push(b as usize);
            back[b as usize].push(a as usize);
        }
        let mut on = vec![false; n];
        for edges in [forward, back] {
            let mut seen = vec![false; n];
            let mut todo = vec![selected as usize];
            while let Some(i) = todo.pop() {
                if i < n && !std::mem::replace(&mut seen[i], true) {
                    on[i] = true;
                    todo.extend_from_slice(&edges[i]);
                }
            }
        }
        on
    }

    /// The whole graph, with the chain through `selected` in the accent
    /// color. Time O(boxes + links).
    // ponytail: draws everything; cull by viewport when a screen shows it.
    #[must_use]
    pub fn render(&self, selected: Option<u32>) -> DisplayList {
        let c = self.config;
        let on = selected.map(|s| self.chain(s));
        let lit = |i: u32| {
            on.as_ref()
                .is_some_and(|on| on.get(i as usize) == Some(&true))
        };
        let mut items = Vec::new();
        let text = |at, text, bold, paint| Item::Text {
            at,
            text,
            size: c.font,
            bold,
            paint,
            align: Align::Start,
        };
        let fit = chars_that_fit(c.box_w - 8.0, c.font);
        for (column, title) in self.titles.iter().enumerate() {
            for line in wrap(title, chars_that_fit(c.box_w, c.font), 1) {
                let x = column as f32 * (c.box_w + c.gap_x);
                items.push(text(Point { x, y: c.font }, line, true, Paint::Ink));
            }
        }
        // Lit links go last so they lie on top.
        for on_top in [false, true] {
            for &(a, b) in &self.links {
                if (lit(a) && lit(b)) != on_top {
                    continue;
                }
                let (from, to) = (self.rects[a as usize], self.rects[b as usize]);
                let from = Point {
                    x: from.right(),
                    y: from.center().y,
                };
                let to = Point {
                    x: to.origin.x,
                    y: to.center().y,
                };
                let mid = f32::midpoint(from.x, to.x);
                items.push(Item::Curve {
                    from,
                    c1: Point { x: mid, y: from.y },
                    c2: Point { x: mid, y: to.y },
                    to,
                    stroke: if on_top {
                        Stroke::solid(Paint::Accent, 2.0)
                    } else {
                        Stroke::solid(Paint::Rule, 1.0)
                    },
                });
            }
        }
        for (i, (rect, label)) in self.rects.iter().zip(&self.labels).enumerate() {
            if rect.size.w <= 0.0 {
                continue;
            }
            let i = i as u32;
            items.push(Item::Rect {
                rect: *rect,
                fill: Some(if lit(i) {
                    Paint::AccentWash
                } else {
                    Paint::Panel
                }),
                stroke: Some(Stroke::solid(
                    if lit(i) { Paint::Accent } else { Paint::Rule },
                    1.0,
                )),
                radius: 4.0,
                node: Some(i),
            });
            let lines = ((c.box_h - 4.0) / (c.font * 1.2)).max(1.0) as usize;
            for (row, line) in wrap(label, fit, lines).into_iter().enumerate() {
                let at = Point {
                    x: rect.origin.x + 4.0,
                    y: rect.origin.y + c.font * (1.0 + row as f32 * 1.2) + 1.0,
                };
                items.push(text(at, line, false, Paint::Ink));
            }
        }
        DisplayList { items }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two damage boxes, two threats, one control: 0 → 2 → 4 and 1 → 3.
    fn graph() -> TraceGraph {
        TraceGraph::new(
            vec!["Damage".into(), "Threat".into(), "Control".into()],
            [(0, "D0"), (0, "D1"), (1, "T0"), (1, "T1"), (2, "C0")]
                .map(|(c, l)| (c, l.to_owned()))
                .to_vec(),
            vec![(0, 2), (1, 3), (2, 4), (4, 0), (0, 9)],
            GraphConfig::default(),
        )
    }

    #[test]
    fn a_chain_runs_both_ways_and_stops_at_other_branches() {
        assert_eq!(graph().chain(2), [true, false, true, false, true]);
        assert_eq!(graph().chain(1), [false, true, false, true, false]);
    }

    #[test]
    fn boxes_are_hit_where_they_are_drawn_and_bad_links_are_dropped() {
        let g = graph();
        let list = g.render(None);
        for (i, rect) in g.rects.iter().enumerate() {
            assert_eq!(g.hit(rect.center()), Some(i as u32));
            assert_eq!(list.node_at(rect.center()), Some(i as u32));
            assert!(rect.right() <= g.size().w && rect.bottom() <= g.size().h);
        }
        let curves = list
            .items
            .iter()
            .filter(|i| matches!(i, Item::Curve { .. }));
        assert_eq!(curves.count(), 3);
        assert_eq!(g.hit(Point { x: -1.0, y: -1.0 }), None);
    }
}
