//! The data-flow diagram of an item definition (ARC-03), laid out
//! automatically.
//!
//! Components inside the same trust boundaries stand in one column (or more,
//! when there are many) with a titled, dashed frame around them. Data flows
//! run in the gaps between the columns and below them, so no line crosses a
//! box. As soon as one component has a place chosen by the user, flows are
//! drawn as straight lines behind the boxes instead.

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

/// Space between two nested frames and around the innermost one.
const FRAME_PAD: f32 = 9.0;
/// Vertical room each flow end needs on its box.
const END_ROOM: f32 = 9.0;
/// Space around the drawing.
const MARGIN: f32 = 12.0;
/// The most boxes in a column.
const MAX_ROWS: usize = 6;
/// Distance between the lines below the columns.
const BUS_STEP: f32 = 10.0;

/// Where a flow end touches its box.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Left,
    Right,
}

/// How a flow gets from one column to another.
#[derive(Clone, Copy)]
struct Route {
    from: Side,
    to: Side,
    /// The gap the flow leaves into and the gap it arrives from. Gap `g` is
    /// to the right of column `g`.
    out_gap: usize,
    in_gap: usize,
}

/// The parts of each column, top to bottom.
///
/// Parts of the same boundaries share columns. Neighbouring columns are
/// swapped while that shortens the flows, and parts are sorted by the rows
/// of the parts they exchange data with.
fn columns(parts: &[Part], flows: &[&Flow]) -> Vec<Vec<usize>> {
    let mut order: Vec<usize> = (0..parts.len()).collect();
    order.sort_by_key(|&i| (parts[i].boundaries.is_empty(), &parts[i].boundaries));
    let mut cols: Vec<Vec<usize>> = Vec::new();
    for i in order {
        match cols.last_mut() {
            Some(col)
                if col.len() < MAX_ROWS && parts[col[0]].boundaries == parts[i].boundaries =>
            {
                col.push(i);
            }
            _ => cols.push(vec![i]),
        }
    }
    let length = |cols: &[Vec<usize>]| -> usize {
        let at = places(cols, parts.len());
        flows
            .iter()
            .map(|f| at[f.from].0.abs_diff(at[f.to].0))
            .sum()
    };
    let mut best = length(&cols);
    for _ in 0..cols.len() {
        let before = best;
        for i in 1..cols.len() {
            cols.swap(i - 1, i);
            let now = length(&cols);
            if now < best {
                best = now;
            } else {
                cols.swap(i - 1, i);
            }
        }
        if best == before {
            break;
        }
    }
    for c in 0..cols.len() {
        let at = places(&cols, parts.len());
        let row = |i: usize| {
            let rows: Vec<usize> = flows
                .iter()
                .filter_map(|f| match (f.from == i, f.to == i) {
                    (true, false) => Some(f.to),
                    (false, true) => Some(f.from),
                    _ => None,
                })
                .filter(|&o| at[o].0 != c)
                .map(|o| at[o].1)
                .collect();
            // In tenths, so the order does not depend on float compares.
            match rows.len() {
                0 => at[i].1 * 10,
                n => rows.iter().sum::<usize>() * 10 / n,
            }
        };
        let mut keyed: Vec<(usize, usize)> = cols[c].iter().map(|&i| (row(i), i)).collect();
        keyed.sort_by_key(|&(r, _)| r);
        cols[c] = keyed.into_iter().map(|(_, i)| i).collect();
    }
    cols
}

/// The column and row of each of `n` parts.
fn places(cols: &[Vec<usize>], n: usize) -> Vec<(usize, usize)> {
    let mut at = vec![(0, 0); n];
    for (c, col) in cols.iter().enumerate() {
        for (r, &i) in col.iter().enumerate() {
            at[i] = (c, r);
        }
    }
    at
}

fn route(from: usize, to: usize) -> Route {
    use std::cmp::Ordering::{Equal, Greater, Less};
    match from.cmp(&to) {
        Equal => Route {
            from: Side::Right,
            to: Side::Right,
            out_gap: from,
            in_gap: from,
        },
        Less => Route {
            from: Side::Right,
            to: Side::Left,
            out_gap: from,
            in_gap: to - 1,
        },
        Greater => Route {
            from: Side::Left,
            to: Side::Right,
            out_gap: from - 1,
            in_gap: to,
        },
    }
}

/// Draws the diagram and returns it with its extent. A box rectangle carries
/// its part's position as its node, for click-through. Flows that name no part
/// are left out.
///
/// Time O(c^2 f + p log p + b p^2) for c columns, space O(p + f).
#[must_use]
pub fn data_flow_diagram(
    parts: &[Part],
    boundaries: &[String],
    flows: &[Flow],
    config: DiagramConfig,
) -> (DisplayList, Size) {
    data_flow_diagram_with_positions(parts, boundaries, flows, config, &[])
}

/// Draws the diagram using optional saved top-left origins for placed parts
/// and automatic column placement for the rest. Missing entries in `positions`
/// are treated as automatic and entries past `parts.len()` are ignored.
///
/// Time O(c^2 f + p log p + b p^2) for c columns, space O(p + f).
#[must_use]
pub fn data_flow_diagram_with_positions(
    parts: &[Part],
    boundaries: &[String],
    flows: &[Flow],
    config: DiagramConfig,
    positions: &[Option<Point>],
) -> (DisplayList, Size) {
    let c = config;
    let flows: Vec<&Flow> = flows
        .iter()
        .filter(|f| f.from < parts.len() && f.to < parts.len())
        .collect();
    let cols = columns(parts, &flows);
    let at = places(&cols, parts.len());
    let routes: Vec<Route> = flows
        .iter()
        .map(|f| route(at[f.from].0, at[f.to].0))
        .collect();

    let title_h = c.font * 1.8;
    let depth = parts.iter().map(|p| p.boundaries.len()).max().unwrap_or(0);
    let pad = depth as f32 * FRAME_PAD;
    let heads = depth as f32 * title_h;

    // Flow ends by part and side, each with the flow and whether it starts
    // there, sorted by where the other end is.
    let mut ends: Vec<[Vec<(usize, bool)>; 2]> = vec![[Vec::new(), Vec::new()]; parts.len()];
    for (n, (f, r)) in flows.iter().zip(&routes).enumerate() {
        ends[f.from][r.from as usize].push((n, true));
        ends[f.to][r.to as usize].push((n, false));
    }
    for sides in &mut ends {
        for side in sides {
            side.sort_by_key(|&(n, starts)| {
                let other = if starts { flows[n].to } else { flows[n].from };
                (routes[n].out_gap != routes[n].in_gap, at[other].1, n)
            });
        }
    }

    // The vertical lines of each gap; a flow over several columns has one in
    // the first gap and one in the last.
    let mut lanes = vec![0_usize; cols.len()];
    let lane_of: Vec<(usize, usize)> = routes
        .iter()
        .map(|r| {
            let mut next = |g: usize| {
                lanes[g] += 1;
                lanes[g] - 1
            };
            let out = next(r.out_gap);
            if r.in_gap == r.out_gap {
                (out, out)
            } else {
                (out, next(r.in_gap))
            }
        })
        .collect();

    let mut rects = vec![Rect::new(0.0, 0.0, 0.0, 0.0); parts.len()];
    let mut gap_x = Vec::with_capacity(cols.len());
    let (mut x, mut bottom) = (MARGIN + pad, 0.0_f32);
    for (col, &lanes) in cols.iter().zip(&lanes) {
        let mut y = MARGIN + heads;
        for &i in col {
            let most = ends[i].iter().map(Vec::len).max().unwrap_or(0);
            let h = c.box_h.max(END_ROOM * (most + 1) as f32);
            rects[i] = Rect::new(x, y, c.box_w, h);
            y += h + c.gap_y;
            bottom = bottom.max(y - c.gap_y);
        }
        gap_x.push(x + c.box_w + pad + 10.0);
        x += c.box_w + 2.0 * pad + 20.0 + lanes as f32 * c.lane_w;
    }
    let mut manual = false;
    for (i, rect) in rects.iter_mut().enumerate() {
        if let Some(origin) = positions.get(i).copied().flatten() {
            rect.origin = origin;
            manual = true;
        }
    }

    let mut items = Vec::new();
    let mut extent = Point::new(0.0, 0.0);
    let mut reach = |x: f32, y: f32| {
        extent = Point::new(extent.x.max(x), extent.y.max(y));
    };
    let text = |x, y, text, bold, paint| Item::Text {
        at: Point::new(x, y),
        text,
        size: c.font,
        bold,
        paint,
        align: Align::Start,
    };
    for rect in &rects {
        reach(rect.right(), rect.bottom());
    }

    for (b, name) in boundaries.iter().enumerate() {
        for (frame, rect_w) in frames(parts, &rects, &cols, b, title_h, manual) {
            reach(frame.right(), frame.bottom());
            items.push(Item::Rect {
                rect: frame,
                fill: None,
                stroke: Some(Stroke::dashed(Paint::Graphite, 1.0)),
                radius: 6.0,
                node: None,
            });
            let fit = chars_that_fit(rect_w - 8.0, c.font);
            for line in wrap(name, fit, 1) {
                items.push(text(
                    frame.origin.x + 6.0,
                    frame.origin.y + c.font * 1.1,
                    line,
                    false,
                    Paint::Graphite,
                ));
            }
        }
    }

    let label = |x: f32, y: f32, label: &str| {
        wrap(label, chars_that_fit(c.lane_w - 3.0, c.font), 1)
            .into_iter()
            .map(move |line| text(x, y, line, false, Paint::Ink))
    };
    if manual {
        for (n, f) in flows.iter().enumerate() {
            let twin = flows[..n]
                .iter()
                .filter(|o| {
                    (o.from.min(o.to), o.from.max(o.to)) == (f.from.min(f.to), f.from.max(f.to))
                })
                .count();
            let Some((a, b)) = straight(rects[f.from], rects[f.to], twin as f32 * 14.0) else {
                continue;
            };
            push_arrow(&mut items, vec![a, b]);
            let mid = Point::new(f32::midpoint(a.x, b.x), f32::midpoint(a.y, b.y));
            reach(mid.x + c.lane_w, mid.y);
            items.extend(label(mid.x + 4.0, mid.y - 3.0, &f.label));
        }
    } else {
        let end = |part: usize, side: Side, n: usize, starts: bool| {
            let (r, list) = (rects[part], &ends[part][side as usize]);
            let place = list.iter().position(|&e| e == (n, starts)).unwrap_or(0);
            let x = match side {
                Side::Left => r.origin.x,
                Side::Right => r.right(),
            };
            let y = r.origin.y + r.size.h * (place + 1) as f32 / (list.len() + 1) as f32;
            Point::new(x, y)
        };
        let mut bus = bottom + pad + BUS_STEP;
        // The level pieces of all lines, and the names with the room each has
        // to move along its line.
        let (mut level, mut names) = (Vec::new(), Vec::new());
        for (n, (f, r)) in flows.iter().zip(&routes).enumerate() {
            let (a, b) = (end(f.from, r.from, n, true), end(f.to, r.to, n, false));
            let out_x = gap_x[r.out_gap] + lane_of[n].0 as f32 * c.lane_w;
            let in_x = gap_x[r.in_gap] + lane_of[n].1 as f32 * c.lane_w;
            let mut points = vec![a, Point::new(out_x, a.y)];
            let (label_y, room) = if r.out_gap == r.in_gap && (a.y - b.y).abs() < 2.0 * c.font {
                // Too short to write beside.
                (a.y.min(b.y) - 3.0, 0.0)
            } else if r.out_gap == r.in_gap {
                (
                    f32::midpoint(a.y, b.y) + c.font / 3.0,
                    (a.y - b.y).abs() / 2.0 - c.font,
                )
            } else {
                points.extend([Point::new(out_x, bus), Point::new(in_x, bus)]);
                bus += BUS_STEP;
                (bus - BUS_STEP - 3.0, 0.0)
            };
            names.push((out_x + 2.0, label_y, room, &f.label));
            points.extend([Point::new(in_x, b.y), b]);
            for p in &points {
                reach(p.x, p.y);
            }
            reach(out_x + c.lane_w - 4.0, label_y);
            level.extend(
                points
                    .windows(2)
                    .filter(|w| (w[0].y - w[1].y).abs() < 0.1)
                    .map(|w| {
                        let (left, right) = (w[0].x.min(w[1].x), w[0].x.max(w[1].x));
                        (left, right, w[0].y)
                    }),
            );
            push_arrow(&mut items, points);
        }
        for (x, middle, room, name) in names {
            let free = |y: &f32| {
                !level.iter().any(|&(left, right, line)| {
                    left < x + c.lane_w - 6.0
                        && right > x
                        && line > y - c.font
                        && line < y + c.font / 3.0
                })
            };
            // The nearest place to the middle that no line crosses.
            let y = (0_u16..)
                .map(|step| f32::from(step) * 2.0)
                .take_while(|away| *away <= room)
                .flat_map(|away| [middle + away, middle - away])
                .find(free)
                .unwrap_or(middle);
            items.extend(label(x, y, name));
        }
    }

    let fit = chars_that_fit(c.box_w - 12.0, c.font);
    for &i in cols.iter().flatten() {
        let rect = rects[i];
        items.push(Item::Rect {
            rect,
            fill: Some(Paint::Panel),
            stroke: Some(Stroke::solid(Paint::Ink, 1.0)),
            radius: 4.0,
            node: u32::try_from(i).ok(),
        });
        let rows = ((rect.size.h - c.font * 0.4) / (c.font * 1.25)).max(1.0) as usize;
        let lines = wrap(&parts[i].label, fit, rows.min(2));
        let block = lines.len() as f32 * c.font * 1.25;
        let mut line_y = rect.origin.y + (rect.size.h - block) / 2.0 + c.font * 0.95;
        for line in lines {
            items.push(text(rect.origin.x + 6.0, line_y, line, true, Paint::Ink));
            line_y += c.font * 1.25;
        }
    }
    let size = Size::new(extent.x + MARGIN, extent.y + MARGIN);
    (DisplayList { items }, size)
}

/// The frames of boundary `b`, each with the room for its title. One frame
/// holds all members when nothing else is in the way; otherwise each column,
/// or with places chosen by the user each member, has its own.
fn frames(
    parts: &[Part],
    rects: &[Rect],
    cols: &[Vec<usize>],
    b: usize,
    title_h: f32,
    manual: bool,
) -> Vec<(Rect, f32)> {
    // Outer boundaries need room for the frames and titles inside them.
    let level = |i: usize| {
        let at = parts[i].boundaries.iter().position(|&x| x == b)?;
        Some(parts[i].boundaries.len() - at)
    };
    let around = |group: &[usize]| {
        let level = group.iter().filter_map(|&i| level(i)).max()? as f32;
        let hull = group
            .iter()
            .filter_map(|&i| rects.get(i).copied())
            .reduce(|a, r| a.union(&r))?;
        let pad = level * FRAME_PAD;
        let (x, y) = (
            (hull.origin.x - pad).max(0.0),
            (hull.origin.y - level * title_h).max(0.0),
        );
        Some(Rect::new(
            x,
            y,
            hull.right() + pad - x,
            hull.bottom() + pad - y,
        ))
    };
    let members: Vec<usize> = cols
        .iter()
        .flatten()
        .copied()
        .filter(|&i| level(i).is_some())
        .collect();
    let clear = |frame: &Rect| {
        rects
            .iter()
            .enumerate()
            .all(|(i, r)| level(i).is_some() || !frame.intersects(r))
    };
    let groups: Vec<Vec<usize>> = match around(&members) {
        None => return Vec::new(),
        Some(all) if clear(&all) => vec![members],
        Some(_) if manual => members.into_iter().map(|i| vec![i]).collect(),
        Some(_) => cols
            .iter()
            .filter(|col| col.first().is_some_and(|&i| level(i).is_some()))
            .cloned()
            .collect(),
    };
    groups
        .iter()
        .filter_map(|g| around(g).map(|r| (r, r.size.w)))
        .collect()
}

/// The line between the borders of two boxes, moved sideways by `shift`;
/// `None` when the boxes overlap or are the same.
fn straight(from: Rect, to: Rect, shift: f32) -> Option<(Point, Point)> {
    let (a, b) = (from.center(), to.center());
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let length = dx.hypot(dy);
    if length < 1.0 || from.intersects(&to) {
        return None;
    }
    let (sx, sy) = (-dy / length * shift, dx / length * shift);
    let border = |r: Rect, from: Point, dx: f32, dy: f32| {
        let reach = |d: f32, side: f32| if d == 0.0 { f32::MAX } else { side / d.abs() };
        let t = reach(dx, r.size.w / 2.0).min(reach(dy, r.size.h / 2.0));
        Point::new(from.x + dx * t + sx, from.y + dy * t + sy)
    };
    Some((border(from, a, dx, dy), border(to, b, -dx, -dy)))
}

/// Adds a line through `points` with an arrowhead at its end.
fn push_arrow(items: &mut Vec<Item>, points: Vec<Point>) {
    let stroke = Stroke::solid(Paint::Graphite, 1.0);
    let head = match points.as_slice() {
        [.., before, tip] => {
            let (dx, dy) = (before.x - tip.x, before.y - tip.y);
            let length = dx.hypot(dy).max(1.0);
            let (ux, uy) = (dx / length * 6.0, dy / length * 6.0);
            vec![
                Point::new(tip.x + ux - uy / 2.0, tip.y + uy + ux / 2.0),
                *tip,
                Point::new(tip.x + ux + uy / 2.0, tip.y + uy - ux / 2.0),
            ]
        }
        _ => return,
    };
    items.push(Item::Polyline { points, stroke });
    items.push(Item::Polyline {
        points: head,
        stroke,
    });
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

    fn flow(from: usize, to: usize) -> Flow {
        Flow {
            from,
            to,
            label: "DF00".into(),
        }
    }

    fn boxes(list: &DisplayList) -> Vec<(usize, Rect)> {
        let mut out: Vec<_> = list
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Rect {
                    rect,
                    node: Some(n),
                    ..
                } => Some((*n as usize, *rect)),
                _ => None,
            })
            .collect();
        out.sort_by_key(|(n, _)| *n);
        out
    }

    fn dashed(list: &DisplayList) -> Vec<Rect> {
        list.items
            .iter()
            .filter_map(|i| match i {
                Item::Rect {
                    rect,
                    stroke: Some(s),
                    ..
                } if s.dashed => Some(*rect),
                _ => None,
            })
            .collect()
    }

    /// The flow lines without their arrowheads.
    fn lines(list: &DisplayList) -> Vec<Vec<Point>> {
        let all: Vec<_> = list
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Polyline { points, .. } => Some(points.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(all.len() % 2, 0, "each line has an arrowhead");
        all.into_iter().step_by(2).collect()
    }

    fn zones() -> Vec<String> {
        ["zone", "other", "third"].map(str::to_owned).to_vec()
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
        let places = [
            None,
            Some(Point::new(1200.0, 60.0)),
            None,
            Some(Point::new(300.0, 10.0)),
            Some(Point::new(700.0, 400.0)),
        ];
        for positions in [&[][..], &places[..]] {
            let (list, size) = data_flow_diagram_with_positions(
                &parts,
                &zones(),
                &[],
                DiagramConfig::default(),
                positions,
            );
            // Each member is in as many frames as it has boundaries.
            for (n, rect) in boxes(&list) {
                let around = dashed(&list)
                    .iter()
                    .filter(|f| f.contains(rect.center()))
                    .count();
                assert_eq!(around, parts[n].boundaries.len(), "part {n}");
                assert!(rect.bottom() <= size.h && rect.right() <= size.w);
            }
        }
    }

    #[test]
    fn no_line_runs_through_the_name_of_a_flow() {
        // One controller with a line to each of six others in its column.
        let parts = ["a", "b", "c", "d", "e", "f", "g"].map(|l| part(l, &[0]));
        let flows = [1, 2, 3, 4, 5, 6].map(|other| flow(0, other));
        let c = DiagramConfig::default();
        let (list, _) = data_flow_diagram(&parts, &zones(), &flows, c);
        let mut names = 0;
        for item in &list.items {
            let Item::Text { at, text, .. } = item else {
                continue;
            };
            if text != "DF00" {
                continue;
            }
            names += 1;
            for w in lines(&list).iter().flat_map(|l| l.windows(2)) {
                let level = (w[0].y - w[1].y).abs() < 0.1;
                let over = w[0].x.min(w[1].x) < at.x && w[0].x.max(w[1].x) > at.x;
                let through = w[0].y > at.y - c.font * 0.8 && w[0].y < at.y + 1.0;
                assert!(!(level && over && through), "{at:?} {w:?}");
            }
        }
        assert_eq!(names, 6);
    }

    #[test]
    fn each_boundary_is_one_titled_column() {
        let parts = [
            part("a", &[0]),
            part("b", &[1]),
            part("c", &[0]),
            part("d", &[1]),
        ];
        let (list, _) = data_flow_diagram(&parts, &zones(), &[], DiagramConfig::default());
        let b = boxes(&list);
        assert_eq!(b[0].1.origin.x, b[2].1.origin.x);
        assert_eq!(b[1].1.origin.x, b[3].1.origin.x);
        assert!(b[0].1.right() < b[1].1.origin.x);
        assert_eq!(dashed(&list).len(), 2);
        let texts: Vec<_> = list
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert!(texts.contains(&"zone") && texts.contains(&"other"));
    }

    #[test]
    fn no_flow_crosses_a_box_and_bad_ones_are_dropped() {
        // Every pair of twelve parts in four zones, both ways and to itself.
        let parts: Vec<Part> = (0..12)
            .map(|i| {
                part(
                    "part",
                    if i % 4 == 3 {
                        &[]
                    } else {
                        &[[0], [1], [2]][i % 4]
                    },
                )
            })
            .collect();
        let mut flows: Vec<Flow> = (0..12)
            .flat_map(|a| (0..12).map(move |b| flow(a, b)))
            .collect();
        flows.push(flow(0, 99));
        let (list, size) = data_flow_diagram(&parts, &zones(), &flows, DiagramConfig::default());
        let (boxes, lines) = (boxes(&list), lines(&list));
        assert_eq!(lines.len(), 144);
        for line in &lines {
            for pair in line.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                assert!(a.x == b.x || a.y == b.y, "only straight angles");
                let span = Rect::new(
                    a.x.min(b.x),
                    a.y.min(b.y),
                    (a.x - b.x).abs(),
                    (a.y - b.y).abs(),
                );
                for (n, r) in &boxes {
                    assert!(!span.intersects(&r.inflate(-0.5)), "line over box {n}");
                }
            }
            assert!(
                line.iter()
                    .all(|p| p.x >= 0.0 && p.y >= 0.0 && p.x <= size.w && p.y <= size.h)
            );
        }
        // Flow ends of one box never touch the same spot.
        let mut tips: Vec<(i32, i32)> = lines
            .iter()
            .flat_map(|l| [l[0], l[l.len() - 1]])
            .map(|p| ((p.x * 100.0) as i32, (p.y * 100.0) as i32))
            .collect();
        tips.sort_unstable();
        tips.dedup();
        assert_eq!(tips.len(), 288);
        for (n, rect) in boxes {
            assert_eq!(list.node_at(rect.center()), u32::try_from(n).ok());
        }
    }

    #[test]
    fn connected_columns_stand_next_to_each_other() {
        let parts = [part("a", &[0]), part("b", &[1]), part("c", &[2])];
        let flows = [flow(0, 2), flow(2, 0), flow(2, 1)];
        let (list, _) = data_flow_diagram(&parts, &zones(), &flows, DiagramConfig::default());
        let x: Vec<f32> = boxes(&list).iter().map(|(_, r)| r.origin.x).collect();
        assert!(x[2] > x[0].min(x[1]) && x[2] < x[0].max(x[1]));
    }

    #[test]
    fn many_parts_of_a_boundary_use_more_columns_in_one_frame() {
        let parts: Vec<Part> = (0..MAX_ROWS + 1).map(|_| part("p", &[0])).collect();
        let (list, _) = data_flow_diagram(&parts, &zones(), &[], DiagramConfig::default());
        let b = boxes(&list);
        assert!(b[MAX_ROWS].1.origin.x > b[0].1.right());
        assert_eq!(dashed(&list).len(), 1);
    }

    #[test]
    fn placed_boxes_keep_their_place_and_flows_meet_their_borders() {
        let cfg = DiagramConfig::default();
        let parts = [part("ecu", &[0]), part("gw", &[]), part("far", &[])];
        let flows = [flow(0, 2), flow(2, 0), flow(1, 1)];
        let positions = [
            Some(Point::new(4.0, 3.0)),
            None,
            Some(Point::new(500.0, 420.0)),
            Some(Point::new(999.0, 999.0)),
        ];
        let (auto, _) = data_flow_diagram(&parts, &zones(), &flows, cfg);
        let (list, size) =
            data_flow_diagram_with_positions(&parts, &zones(), &flows, cfg, &positions);
        let b = boxes(&list);
        assert_eq!(b[0].1.origin, Point::new(4.0, 3.0));
        assert_eq!(b[1].1.origin, boxes(&auto)[1].1.origin);
        assert_eq!(b[2].1.origin, Point::new(500.0, 420.0));
        assert!(size.w >= b[2].1.right() + 12.0 && size.h >= b[2].1.bottom() + 12.0);
        let lines = lines(&list);
        // The two flows between the same boxes do not lie on each other.
        assert_eq!(lines.len(), 2);
        assert_ne!(lines[0][0], lines[1][1]);
        assert!(b[0].1.inflate(0.5).contains(lines[0][0]));
        assert!(b[2].1.inflate(0.5).contains(lines[0][1]));
        assert!(!b[0].1.inflate(-0.5).contains(lines[0][0]));
    }

    #[test]
    fn no_positions_is_the_same_as_automatic() {
        let parts = [part("free", &[]), part("zoned", &[0])];
        let flows = [flow(1, 0)];
        let cfg = DiagramConfig::default();
        assert_eq!(
            data_flow_diagram(&parts, &zones(), &flows, cfg),
            data_flow_diagram_with_positions(&parts, &zones(), &flows, cfg, &[None, None, None])
        );
    }
}
