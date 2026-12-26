//! The part of a project a model gets to read (AI-04): bounded, and only
//! from a project the caller may read.

use std::collections::BTreeSet;

use aegis_model::{ElementKind, ElementRef, Project};

/// Maximum number of elements in one context.
pub const MAX_CONTEXT_ITEMS: usize = 64;

/// Maximum characters of the element list.
pub const MAX_CONTEXT_CHARS: usize = 16_000;

/// Maximum characters of the item description at the top.
const MAX_ITEM_CHARS: usize = 2_000;

/// A bounded snapshot of readable project facts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextBundle {
    /// Visual IDs of the elements in `rendered` (e.g. `"C01"`, `"A01"`).
    pub ids: BTreeSet<String>,
    /// The item description and one line per element.
    pub rendered: String,
}

/// Builds the [`ContextBundle`] of `project`. Time O(elements).
///
/// The caller must already have been authorized for `Permission::Read` on the
/// project before calling this function.
#[must_use]
pub fn build_context(project: &Project) -> ContextBundle {
    let mut ids = BTreeSet::new();
    let mut rendered = String::new();
    if let Some(item) = [ElementRef::ItemDescription, ElementRef::Project]
        .into_iter()
        .find_map(|target| project.description(target).filter(|t| !t.trim().is_empty()))
    {
        rendered.push_str("Item: ");
        rendered.extend(item.trim().chars().take(MAX_ITEM_CHARS));
        rendered.push('\n');
    }
    rendered.push_str("Project elements:");
    let mut left = MAX_CONTEXT_CHARS;

    // An element that does not fit is left out whole, so every ID in `ids`
    // is one the model really saw.
    let mut push = |id: Option<String>, kind: &str, name: &str| {
        let Some(id) = id else { return };
        let line = format!("\n[{id}] ({kind}) {name}");
        let chars = line.chars().count();
        if ids.len() >= MAX_CONTEXT_ITEMS || chars > left {
            return;
        }
        left -= chars;
        rendered.push_str(&line);
        ids.insert(id);
    };

    for (idx, _, c) in project.components() {
        push(project.component_visual_id(idx), "component", c.name());
    }
    for (idx, _, a) in project.assets() {
        push(project.asset_visual_id(idx), "asset", a.name());
    }
    for (idx, _, d) in project.damage_scenarios() {
        push(project.damage_scenario_visual_id(idx), "damage", d.name());
    }
    for (idx, _, t) in project.threat_scenarios() {
        push(project.threat_scenario_visual_id(idx), "threat", t.name());
    }
    for (id, el) in project.elements(ElementKind::Requirement) {
        push(project.element_visual_id(id), "requirement", el.name());
    }
    for (idx, _, sc) in project.security_controls() {
        push(
            project.security_control_visual_id(idx),
            "control",
            sc.name(),
        );
    }
    ContextBundle { ids, rendered }
}
