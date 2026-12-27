//! The test plan (job 268): what a tester should try, as an Excel workbook
//! with the columns the import of findings reads. The tester writes the
//! result into the same file, and each answer finds its threat or
//! requirement again by the project ID.
//!
//! A row says "Not tested" until the tester changes it. An empty status
//! would mean an open finding ([`crate::findings`]), so a plan that comes
//! back half done would report every untested threat as a weakness.

use aegis_model::{ElementKind, ElementRef, LinkTarget};

use crate::i18n::Catalog;
use crate::pages;
use crate::systems::{Scope, SystemView, selection_systems};
use crate::view::Selection;
use crate::workspace::Workspace;

use super::doc::description_of;
use super::markdown::plain;

/// The position of the status column.
pub(super) const STATUS: usize = 6;

/// The header and one row for each threat, worst risk first, and each
/// requirement that `view` shows. What does not apply is left out.
/// Time O(project).
pub(super) fn rows(ws: &Workspace, view: &SystemView, words: &Catalog) -> Vec<Vec<String>> {
    let project = ws.project();
    let scope = Scope::new(project, view);
    let out_of_play = project.applicability();
    let row = |id: &str, title: &str, priority: &str, task: &str, place: &str, links: &str| {
        let mut row: Vec<String> = [&format!("TP-{id}"), title, priority, task, place, links]
            .map(str::to_owned)
            .into();
        row.push(words.tr("test-plan-not-tested"));
        // Severity, description, recommendation, evidence: the tester's.
        row.resize(11, String::new());
        row
    };
    let mut out = vec![
        [
            "test-plan-id",
            "test-plan-title",
            "test-plan-priority",
            "test-plan-task",
            "test-plan-place",
            "test-plan-status",
            "test-plan-severity",
            "test-plan-description",
            "test-plan-advice",
            "test-plan-evidence",
        ]
        .map(|id| words.tr(id))
        .to_vec(),
    ];
    // The name the manual gives; the import knows it in every language.
    out[0].insert(STATUS - 1, "TARA ID".to_owned());
    for r in pages::risk_rows_in(ws, words) {
        if out_of_play.is_excluded(ElementRef::Threat(r.id))
            || !scope.shows(|u| Some(u.threat(project.threat_scenario_idx(&r.id)?)))
        {
            continue;
        }
        let mut task = Vec::new();
        if let Some(step) = &r.deciding_step {
            task.push(words.tr_with("test-plan-way-in", &[("step", &step.label)]));
        }
        if let Some(controls) = pages::reduced_by_text(&r, words) {
            task.push(words.tr_with("test-plan-stopped-by", &[("controls", &controls)]));
        }
        if !r.damage.is_empty() {
            task.push(words.tr_with("test-plan-harm", &[("damage", &r.damage)]));
        }
        let mut links = vec![r.visual_id.as_str()];
        links.extend(r.reduced_by.iter().map(|c| c.visual_id.as_str()));
        let priority = r.inherent.as_ref().map_or("", |v| &v.label);
        out.push(row(
            &r.visual_id,
            &r.threat,
            priority,
            &task.join("\n"),
            &r.asset,
            &links.join(" "),
        ));
    }
    for (id, requirement) in project.elements(ElementKind::Requirement) {
        let element = ElementRef::Element(id);
        let shown = !scope.is_on()
            || requirement.links().iter().any(|&link| {
                let on = match link {
                    LinkTarget::Goal(g) => Selection::Goal(g),
                    LinkTarget::Control(c) => Selection::Control(c),
                    LinkTarget::Component(c) => Selection::Component(c),
                    _ => return false,
                };
                scope.shows(|u| selection_systems(project, u, on))
            });
        if out_of_play.is_excluded(element) || !shown {
            continue;
        }
        let visual_id = project.visual_id(element).unwrap_or_default();
        let mut task = vec![words.tr("test-plan-check")];
        task.extend(description_of(ws, element, words.language()).map(|text| plain(&text)));
        out.push(row(
            &visual_id,
            requirement.name(),
            "",
            &task.join("\n"),
            "",
            &visual_id,
        ));
    }
    out
}
