//! The traceability graph (TRC-05): as a report figure, in panels of as many
//! threat scenarios as fit a page, each with what leads to it and from it; and
//! whole, for the screen.

use std::sync::Arc;

use aegis_canvas::{GraphConfig, TraceGraph};
use aegis_model::ElementNamesDef;

use super::doc::{FIGURE_H, Figure, Panel, risk_text};
use crate::i18n::Catalog;
use crate::pages;
use crate::relations::{self, RelationKey};
use crate::table;
use crate::view::Selection;
use crate::workspace::Workspace;

const COLUMNS: usize = 5;
const CONFIG: GraphConfig = GraphConfig {
    box_w: 84.0,
    box_h: 24.0,
    gap_x: 20.0,
    gap_y: 5.0,
    font: 7.0,
};
/// Boxes of one column that fit a panel under its title.
const ROWS: usize =
    ((FIGURE_H - CONFIG.font - 2.0 * CONFIG.gap_y) / (CONFIG.box_h + CONFIG.gap_y)) as usize;

/// The boxes of one panel: per column, the element and its label; and links
/// between `(column, row)` pairs.
#[derive(Default)]
struct Sheet {
    columns: [Vec<(Option<Selection>, String)>; COLUMNS],
    links: Vec<((usize, usize), (usize, usize))>,
}

impl Sheet {
    /// The row of `element` in `column`, added when new.
    fn place(
        &mut self,
        column: usize,
        element: Selection,
        label: impl FnOnce() -> String,
    ) -> usize {
        let boxes = &mut self.columns[column];
        boxes
            .iter()
            .position(|(e, _)| *e == Some(element))
            .unwrap_or_else(|| {
                boxes.push((Some(element), label()));
                boxes.len() - 1
            })
    }

    fn link(&mut self, from: (usize, usize), to: (usize, usize)) {
        if !self.links.contains(&(from, to)) {
            self.links.push((from, to));
        }
    }

    /// Adds one threat and its chain. Time O(links of the chain x rows).
    fn add(
        &mut self,
        ws: &Workspace,
        shows: &dyn Fn(Selection) -> bool,
        threat: Selection,
        risk: String,
    ) {
        let project = ws.project();
        let label = |s| {
            format!(
                "{} {}",
                pages::selection_visual_id(project, s),
                table::selection_label(project, s)
            )
        };
        let linked = |key, from| {
            let mut links = relations::related(project, key, from);
            links.retain(|&s| shows(s));
            links
        };
        let t = (1, self.place(1, threat, || label(threat)));
        let r = (2, self.place(2, threat, || risk));
        self.link(t, r);
        for damage in linked(RelationKey::THREAT_DAMAGES, threat) {
            let d = (0, self.place(0, damage, || label(damage)));
            self.link(d, t);
        }
        for goal in linked(RelationKey::THREAT_GOAL, threat) {
            let g = (3, self.place(3, goal, || label(goal)));
            self.link(r, g);
            for control in linked(RelationKey::GOAL_CONTROLS, goal) {
                let c = (4, self.place(4, control, || label(control)));
                self.link(g, c);
            }
        }
        for claim in linked(RelationKey::THREAT_CLAIM, threat) {
            let g = (3, self.place(3, claim, || label(claim)));
            self.link(r, g);
        }
    }

    /// Lays the boxes out, column by column.
    fn lay_out(&self, titles: &[String], config: GraphConfig) -> TraceGraph {
        let mut start = [0_usize; COLUMNS];
        let mut boxes = Vec::new();
        for (c, column) in self.columns.iter().enumerate() {
            start[c] = boxes.len();
            boxes.extend(column.iter().map(|(_, label)| (c, label.clone())));
        }
        let at = |(c, row): (usize, usize)| {
            (row < self.columns[c].len() && self.columns[c][row].0.is_some())
                .then(|| u32::try_from(start[c] + row).ok())
                .flatten()
        };
        let links = self
            .links
            .iter()
            .filter_map(|&(a, b)| Some((at(a)?, at(b)?)))
            .collect();
        TraceGraph::new(titles.to_vec(), boxes, links, config)
    }

    fn fits(&self) -> bool {
        self.columns.iter().all(|c| c.len() <= ROWS)
    }

    /// The drawing. A column longer than a page ends with `+N`.
    fn panel(mut self, titles: &[String], caption: String) -> Panel {
        for column in &mut self.columns {
            if column.len() > ROWS {
                let hidden = column.len() - (ROWS - 1);
                column.truncate(ROWS - 1);
                column.push((None, format!("+{hidden}")));
            }
        }
        let graph = self.lay_out(titles, CONFIG);
        Panel {
            caption,
            size: (graph.size().w, graph.size().h),
            list: Arc::new(graph.render(None)),
        }
    }
}

fn titles(names: &ElementNamesDef, catalog: &Catalog) -> [String; COLUMNS] {
    [
        names.damage_scenario.plural.to_string(),
        names.threat_scenario.plural.to_string(),
        catalog.tr("risk-after-controls"),
        catalog.tr("section-goals-claims-short"),
        names.security_control.plural.to_string(),
    ]
}

/// The whole graph for a screen, not cut into pages. Boxes are numbered
/// column by column.
#[derive(Debug)]
pub struct ScreenGraph {
    /// The laid out boxes and links.
    pub graph: TraceGraph,
    /// The column titles.
    pub titles: Vec<String>,
    /// Per box: its column, the element it opens and its text. A risk box
    /// opens its threat.
    pub boxes: Vec<(usize, Selection, String)>,
}

/// The graph of the elements `shows` accepts.
// ponytail: finds a box by scanning its column, O(boxes²) at worst; index by
// element if a large project makes opening the graph slow.
#[must_use]
pub fn screen_graph(
    ws: &Workspace,
    shows: &dyn Fn(Selection) -> bool,
    names: &ElementNamesDef,
    catalog: &Catalog,
) -> ScreenGraph {
    let titles = titles(names, catalog);
    let mut sheet = Sheet::default();
    for row in pages::risk_rows(ws) {
        let threat = Selection::Threat(row.id);
        if shows(threat) {
            let risk = format!("{} {}", row.visual_id, risk_text(row.residual.as_ref()));
            sheet.add(ws, shows, threat, risk);
        }
    }
    let graph = sheet.lay_out(&titles, GraphConfig::default());
    let boxes = sheet
        .columns
        .into_iter()
        .enumerate()
        .flat_map(|(c, column)| {
            column
                .into_iter()
                .filter_map(move |(element, label)| Some((c, element?, label)))
        })
        .collect();
    ScreenGraph {
        graph,
        titles: titles.to_vec(),
        boxes,
    }
}

/// The graph of the elements `shows` accepts; `None` without a threat.
/// Time O(threats x links).
pub(crate) fn trace_figure(
    ws: &Workspace,
    shows: &dyn Fn(Selection) -> bool,
    names: &ElementNamesDef,
    catalog: &Catalog,
) -> Option<Figure> {
    let titles = titles(names, catalog);
    let mut sheets: Vec<Sheet> = Vec::new();
    let mut sheet = Sheet::default();
    for row in pages::risk_rows(ws) {
        let threat = Selection::Threat(row.id);
        if !shows(threat) {
            continue;
        }
        let risk = format!("{} {}", row.visual_id, risk_text(row.residual.as_ref()));
        let before: Vec<usize> = sheet.columns.iter().map(Vec::len).collect();
        let links = sheet.links.len();
        sheet.add(ws, shows, threat, risk.clone());
        if !sheet.fits() && before[1] > 0 {
            for (column, len) in sheet.columns.iter_mut().zip(before) {
                column.truncate(len);
            }
            sheet.links.truncate(links);
            sheets.push(std::mem::take(&mut sheet));
            sheet.add(ws, shows, threat, risk);
        }
    }
    if !sheet.columns[1].is_empty() {
        sheets.push(sheet);
    }
    let count = sheets.len().to_string();
    let panels: Vec<Panel> = sheets
        .into_iter()
        .enumerate()
        .map(|(i, s)| {
            let caption = catalog.tr_with(
                "trace-graph-caption",
                &[("page", &(i + 1).to_string()), ("pages", &count)],
            );
            s.panel(&titles, caption)
        })
        .collect();
    (!panels.is_empty()).then_some(Figure { panels, omitted: 0 })
}
