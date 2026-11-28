//! The data-flow diagram of an item definition (ARC-03), laid out
//! automatically.
//!
//! Components stand in one column, those of the same trust boundaries next to
//! each other. Each data flow runs in its own lane to the right, so no line
//! crosses a box. A boundary is drawn as dashed frames around runs of its
//! members only, never around a component outside it, and every box also
//! names its boundaries.

use crate::display::{Align, DisplayList, Item};
use crate::geometry::{Point, Rect, Size};
use crate::style::{Paint, Stroke};
use crate::text::{chars_that_fit, wrap};

/// The measures of the drawing, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DiagramConfig {
    /// Box width.
    pub box_w: f32,
    /// Smallest box height; a box with many flows is taller.
    pub box_h: f32,
    /// Space between boxes.
    pub gap_y: f32,
    /// Width of one flow's lane; it holds the flow's label.
    pub lane_w: f32,
    /// Text size.
    pub font: f32,
}

impl Default for DiagramConfig {
    fn default() -> Self {
        Self {
            box_w: 200.0,
            box_h: 44.0,
            gap_y: 14.0,
            lane_w: 40.0,
            font: 12.0,
        }
    }
}

/// A component.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Part {
    /// Its text.
    pub label: String,
    /// The boundaries it is inside, as positions in the boundary names.
    pub boundaries: Vec<usize>,
}

/// A data flow between two parts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Flow {
    /// Where it starts, a position in the parts.
    pub from: usize,
    /// Where it ends.
    pub to: usize,
    /// A short text, such as its ID.
    pub label: String,
}

/// Space left of the boxes for boundary frames.
const FRAME_ROOM: f32 = 20.0;
/// Distance between nested frames, and how many differ before they repeat.
const FRAME_STEP: f32 = 3.0;
const FRAME_DEPTHS: usize = 5;
/// Vertical room each flow end needs on its box.
const END_ROOM: f32 = 7.0;

/// Draws the diagram and returns it with its extent. A box rectangle carries
/// its part's position as its node, for click-through. Flows that name no part
/// are left out.
///
/// Time O(p log p + f + b x p), space O(p + f).
#[must_use]
pub fn data_flow_diagram(
    parts: &[Part],
    boundaries: &[String],
    flows: &[Flow],
    config: DiagramConfig,
) -> (DisplayList, Size) {
    let c = config;
    let flows: Vec<&Flow> = flows
        .iter()
        .filter(|f| f.from < parts.len() && f.to < parts.len())
        .collect();
    let mut order: Vec<usize> = (0..parts.len()).collect();
    order.sort_by_key(|&i| (parts[i].boundaries.is_empty(), &parts[i].boundaries));

    let mut ends = vec![0_usize; parts.len()];
    for f in &flows {
        ends[f.from] += 1;
        ends[f.to] += 1;
    }
    let mut rects = vec![Rect::new(0.0, 0.0, 0.0, 0.0); parts.len()];
    let mut y = c.gap_y;
    for &i in &order {
        let h = c.box_h.max(END_ROOM * (ends[i] + 1) as f32);
        rects[i] = Rect::new(FRAME_ROOM, y, c.box_w, h);
        y += h + c.gap_y;
    }

    let mut items = Vec::new();
    for b in 0..boundaries.len() {
        let depth = (b % FRAME_DEPTHS) as f32 * FRAME_STEP;
        let inside = |i: &usize| parts[*i].boundaries.contains(&b);
        for run in order.split(|i| !inside(i)).filter(|run| !run.is_empty()) {
            let (first, last) = (rects[run[0]], rects[run[run.len() - 1]]);
            let x = 2.0 + depth;
            let pad = c.gap_y / 2.0 - depth / 3.0;
            items.push(Item::Rect {
                rect: Rect::new(
                    x,
                    first.origin.y - pad,
                    FRAME_ROOM + c.box_w + 10.0 - depth - x,
                    last.bottom() - first.origin.y + 2.0 * pad,
                ),
                fill: None,
                stroke: Some(Stroke::dashed(Paint::Graphite, 1.0)),
                radius: 6.0,
                node: None,
            });
        }
    }

    let text = |x, y, text, bold, paint| Item::Text {
        at: Point::new(x, y),
        text,
        size: c.font,
        bold,
        paint,
        align: Align::Start,
    };
    let right = FRAME_ROOM + c.box_w;
    let mut used = vec![0_usize; parts.len()];
    let mut end_y = |i: usize| {
        used[i] += 1;
        let r = rects[i];
        r.origin.y + r.size.h * used[i] as f32 / (ends[i] + 1) as f32
    };
    for (lane, f) in flows.iter().enumerate() {
        let x = right + 16.0 + lane as f32 * c.lane_w;
        let (from, to) = (end_y(f.from), end_y(f.to));
        let stroke = Stroke::solid(Paint::Graphite, 1.0);
        items.push(Item::Polyline {
            points: vec![
                Point::new(right, from),
                Point::new(x, from),
                Point::new(x, to),
                Point::new(right, to),
            ],
            stroke,
        });
        items.push(Item::Polyline {
            points: vec![
                Point::new(right + 6.0, to - 3.0),
                Point::new(right, to),
                Point::new(right + 6.0, to + 3.0),
            ],
            stroke,
        });
        for line in wrap(&f.label, chars_that_fit(c.lane_w - 3.0, c.font), 1) {
            items.push(text(
                x + 2.0,
                f32::midpoint(from, to) + c.font / 3.0,
                line,
                false,
                Paint::Ink,
            ));
        }
    }

    let fit = chars_that_fit(c.box_w - 12.0, c.font);
    for &i in &order {
        let (rect, part) = (rects[i], &parts[i]);
        items.push(Item::Rect {
            rect,
            fill: Some(Paint::Panel),
            stroke: Some(Stroke::solid(Paint::Ink, 1.0)),
            radius: 4.0,
            node: u32::try_from(i).ok(),
        });
        let inside: Vec<&str> = part
            .boundaries
            .iter()
            .filter_map(|&b| boundaries.get(b).map(String::as_str))
            .collect();
        let mut line_y = rect.origin.y + c.font * 1.2;
        let title_lines = if inside.is_empty() { 2 } else { 1 };
        for line in wrap(&part.label, fit, title_lines) {
            items.push(text(rect.origin.x + 6.0, line_y, line, true, Paint::Ink));
            line_y += c.font * 1.25;
        }
        if !inside.is_empty() {
            for line in wrap(&format!("[{}]", inside.join(", ")), fit, 2) {
                items.push(text(
                    rect.origin.x + 6.0,
                    line_y,
                    line,
                    false,
                    Paint::Graphite,
                ));
                line_y += c.font * 1.25;
            }
        }
    }

    let lanes = if flows.is_empty() {
        0.0
    } else {
        16.0 + flows.len() as f32 * c.lane_w
    };
    (DisplayList { items }, Size::new(right + lanes.max(12.0), y))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(label: &str, boundaries: &[usize]) -> Part {
        Part {
            label: label.into(),
            boundaries: boundaries.to_vec(),
        }
    }

    fn boxes(list: &DisplayList) -> Vec<(u32, Rect)> {
        list.items
            .iter()
            .filter_map(|i| match i {
                Item::Rect {
                    rect,
                    node: Some(n),
                    ..
                } => Some((*n, *rect)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_frame_never_holds_a_component_outside_its_boundary() {
        let parts = [
            part("a", &[0]),
            part("b", &[]),
            part("c", &[1]),
            part("d", &[0, 1]),
            part("e", &[0]),
        ];
        let names = ["zone".to_owned(), "other".to_owned()];
        let (list, size) = data_flow_diagram(&parts, &names, &[], DiagramConfig::default());
        let frames: Vec<Rect> = list
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Rect {
                    rect,
                    stroke: Some(s),
                    ..
                } if s.dashed => Some(*rect),
                _ => None,
            })
            .collect();
        // Each member is in as many frames as it has boundaries.
        for (n, rect) in boxes(&list) {
            let around = frames.iter().filter(|f| f.contains(rect.center())).count();
            assert_eq!(around, parts[n as usize].boundaries.len(), "part {n}");
            assert!(rect.bottom() <= size.h && rect.right() <= size.w);
        }
    }

    #[test]
    fn flows_keep_to_the_right_of_every_box_and_bad_ones_are_dropped() {
        let parts = [part("a", &[]), part("b", &[])];
        let flow = |from, to| Flow {
            from,
            to,
            label: "DF00".into(),
        };
        let (list, size) = data_flow_diagram(
            &parts,
            &[],
            &[flow(0, 1), flow(1, 1), flow(0, 7)],
            DiagramConfig::default(),
        );
        let right = boxes(&list)[0].1.right();
        let lines: Vec<&Vec<Point>> = list
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Polyline { points, .. } => Some(points),
                _ => None,
            })
            .collect();
        assert_eq!(lines.len(), 4, "two flows and their arrowheads");
        for p in lines.into_iter().flatten() {
            assert!(p.x >= right && p.x <= size.w && p.y <= size.h);
        }
        for (n, rect) in boxes(&list) {
            assert_eq!(list.node_at(rect.center()), Some(n));
        }
    }
}
