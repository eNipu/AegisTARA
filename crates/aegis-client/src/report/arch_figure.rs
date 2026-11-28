//! The data-flow diagram of the item definition as a report figure (ARC-03),
//! in as many panels as it needs to stay readable on a page.

use std::sync::Arc;

use aegis_canvas::{DiagramConfig, DisplayList, Flow, Part, Size, data_flow_diagram};
use aegis_model::{ComponentIdx, Project};

use super::doc::{FIGURE_H, Figure, Panel};
use crate::i18n::Catalog;
use crate::systems::Scope;

const CONFIG: DiagramConfig = DiagramConfig {
    box_w: 150.0,
    box_h: 26.0,
    gap_y: 10.0,
    lane_w: 26.0,
    font: 7.0,
};

/// What one panel shows: components, and flows as positions in the list of
/// shown flows.
#[derive(Clone, Default)]
struct Page {
    parts: Vec<ComponentIdx>,
    flows: Vec<usize>,
}

impl Page {
    fn with_part(&mut self, c: ComponentIdx) {
        if !self.parts.contains(&c) {
            self.parts.push(c);
        }
    }
}

/// The elements a view shows.
struct Shown {
    boundaries: Vec<(String, Vec<ComponentIdx>)>,
    /// Source, target and visual ID.
    flows: Vec<(ComponentIdx, ComponentIdx, String)>,
}

impl Shown {
    fn draw(&self, project: &Project, page: &Page) -> (DisplayList, Size) {
        let parts: Vec<Part> = page
            .parts
            .iter()
            .map(|&c| Part {
                label: format!(
                    "{} {}",
                    project.component_visual_id(c).unwrap_or_default(),
                    project.component(c).map_or("", |x| x.name())
                ),
                boundaries: (0..self.boundaries.len())
                    .filter(|&b| self.boundaries[b].1.contains(&c))
                    .collect(),
            })
            .collect();
        let at = |c| page.parts.iter().position(|&p| p == c);
        let flows: Vec<Flow> = page
            .flows
            .iter()
            .filter_map(|&f| {
                let (from, to, label) = &self.flows[f];
                Some(Flow {
                    from: at(*from)?,
                    to: at(*to)?,
                    label: label.clone(),
                })
            })
            .collect();
        let names: Vec<String> = self.boundaries.iter().map(|(n, _)| n.clone()).collect();
        data_flow_diagram(&parts, &names, &flows, CONFIG)
    }

    fn fits(&self, project: &Project, page: &Page) -> bool {
        let (_, size) = self.draw(project, page);
        size.w <= super::pdf::CONTENT_W && size.h <= FIGURE_H
    }

    /// The flows in order, each with its ends, then the components no flow
    /// touches. A panel takes what fits it. Time O((flows + components) x
    /// panel size).
    fn pages(&self, project: &Project, components: &[ComponentIdx]) -> Vec<Page> {
        let mut pages = Vec::new();
        let mut page = Page::default();
        for (f, (from, to, _)) in self.flows.iter().enumerate() {
            let add = |page: &mut Page| {
                page.with_part(*from);
                page.with_part(*to);
                page.flows.push(f);
            };
            let mut next = page.clone();
            add(&mut next);
            if !page.flows.is_empty() && !self.fits(project, &next) {
                pages.push(std::mem::take(&mut page));
                add(&mut page);
            } else {
                page = next;
            }
        }
        for &c in components {
            if self.flows.iter().any(|(a, b, _)| *a == c || *b == c) {
                continue;
            }
            let mut next = page.clone();
            next.with_part(c);
            if !page.parts.is_empty() && !self.fits(project, &next) {
                pages.push(std::mem::take(&mut page));
                page.with_part(c);
            } else {
                page = next;
            }
        }
        if !page.parts.is_empty() {
            pages.push(page);
        }
        pages
    }
}

/// The diagram of the components, data flows and trust boundaries `scope`
/// shows, with the ends of every shown flow; `None` without a component.
pub(crate) fn arch_figure(project: &Project, scope: &Scope, catalog: &Catalog) -> Option<Figure> {
    let components: Vec<ComponentIdx> = project
        .components()
        .map(|(idx, _, _)| idx)
        .filter(|&idx| scope.shows(|u| Some(u.component(idx))))
        .collect();
    let shown = Shown {
        boundaries: project
            .trust_boundaries()
            .filter(|(idx, _, _)| scope.shows(|u| Some(u.trust_boundary(*idx))))
            .map(|(_, _, b)| (b.name().to_owned(), b.components().to_vec()))
            .collect(),
        flows: project
            .data_flows()
            .filter(|(idx, _, _)| scope.shows(|u| Some(u.data_flow(*idx))))
            .map(|(idx, _, f)| {
                (
                    f.from(),
                    f.to(),
                    project.data_flow_visual_id(idx).unwrap_or_default(),
                )
            })
            .collect(),
    };
    let pages = shown.pages(project, &components);
    let count = pages.len().to_string();
    let panels: Vec<Panel> = pages
        .iter()
        .enumerate()
        .map(|(i, page)| {
            let (list, size) = shown.draw(project, page);
            Panel {
                caption: catalog.tr_with(
                    "diagram-caption",
                    &[("page", &(i + 1).to_string()), ("pages", &count)],
                ),
                size: (size.w, size.h),
                list: Arc::new(list),
            }
        })
        .collect();
    (!panels.is_empty()).then_some(Figure { panels, omitted: 0 })
}
