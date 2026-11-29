//! The item definition as one data-flow diagram for the workbench's System
//! Item tab (`SystemItem.dc.html`): every component, trust boundary and data
//! flow of the project, laid out by `aegis_canvas::data_flow_diagram`.

use aegis_canvas::{DiagramConfig, DisplayList, Flow, Part, Size, data_flow_diagram};
use aegis_model::{ComponentId, ComponentIdx, Project, ThreatId};

use crate::relations::{self, RelationKey};
use crate::view::Selection;
use crate::{pages, table};

const CONFIG: DiagramConfig = DiagramConfig {
    box_w: 190.0,
    box_h: 34.0,
    gap_y: 14.0,
    lane_w: 34.0,
    font: 12.0,
};

/// The drawn item definition and what it counts.
#[derive(Clone, Debug)]
pub struct ItemDiagram {
    /// What to draw.
    pub list: DisplayList,
    /// The extent of the drawing.
    pub size: Size,
    /// Number of components drawn.
    pub components: usize,
    /// Number of trust boundaries drawn.
    pub boundaries: usize,
    /// Number of data flows drawn.
    pub flows: usize,
    /// What each component box stands for, in box (node) order.
    pub boxes: Vec<ComponentBox>,
}

/// One component of the drawing and the threats against it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComponentBox {
    /// The component.
    pub id: ComponentId,
    /// `visual id name`.
    pub label: String,
    /// The threats on an asset of this component, each once, as
    /// `visual id · name`, in project order.
    pub threats: Vec<(ThreatId, String)>,
}

/// Each component with the threats on its assets. Time O(threats x links).
fn component_boxes(project: &Project, labels: &[Part]) -> Vec<ComponentBox> {
    let mut boxes: Vec<ComponentBox> = project
        .components()
        .zip(labels)
        .map(|((_, id, _), part)| ComponentBox {
            id,
            label: part.label.clone(),
            threats: Vec::new(),
        })
        .collect();
    let at: std::collections::HashMap<ComponentId, usize> =
        boxes.iter().enumerate().map(|(i, b)| (b.id, i)).collect();
    for (_, id, _) in project.threat_scenarios() {
        let threat = Selection::Threat(id);
        for asset in relations::related(project, RelationKey::THREAT_ASSET, threat) {
            for component in relations::related(project, RelationKey::ASSET_COMPONENT, asset) {
                let Selection::Component(c) = component else {
                    continue;
                };
                if let Some(b) = at.get(&c).and_then(|&i| boxes.get_mut(i))
                    && b.threats.iter().all(|(t, _)| *t != id)
                {
                    let label = format!(
                        "{} · {}",
                        pages::selection_visual_id(project, threat),
                        table::selection_label(project, threat)
                    );
                    b.threats.push((id, label));
                }
            }
        }
    }
    boxes
}

/// Draws all components, boundaries and flows of `project`; `None` when it has
/// no component. Time O(p log p + f + b x p) for p components.
#[must_use]
pub fn item_diagram(project: &Project) -> Option<ItemDiagram> {
    let comps: Vec<ComponentIdx> = project.components().map(|(i, _, _)| i).collect();
    if comps.is_empty() {
        return None;
    }
    let boundaries: Vec<(String, Vec<ComponentIdx>)> = project
        .trust_boundaries()
        .map(|(_, _, b)| (b.name().to_owned(), b.components().to_vec()))
        .collect();
    let parts: Vec<Part> = comps
        .iter()
        .map(|&c| Part {
            label: format!(
                "{} {}",
                project.component_visual_id(c).unwrap_or_default(),
                project.component(c).map_or("", |x| x.name())
            ),
            boundaries: (0..boundaries.len())
                .filter(|&b| boundaries[b].1.contains(&c))
                .collect(),
        })
        .collect();
    let at = |c: ComponentIdx| comps.iter().position(|&p| p == c);
    let flows: Vec<Flow> = project
        .data_flows()
        .filter_map(|(idx, _, f)| {
            Some(Flow {
                from: at(f.from())?,
                to: at(f.to())?,
                label: project.data_flow_visual_id(idx).unwrap_or_default(),
            })
        })
        .collect();
    let names: Vec<String> = boundaries.iter().map(|(n, _)| n.clone()).collect();
    let (list, size) = data_flow_diagram(&parts, &names, &flows, CONFIG);
    let boxes = component_boxes(project, &parts);
    Some(ItemDiagram {
        list,
        size,
        components: parts.len(),
        boundaries: names.len(),
        flows: flows.len(),
        boxes,
    })
}
