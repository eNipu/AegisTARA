//! The risk register as CSV and the attack tree as SVG (jobs 041 and 050).
//! These two exports predate the shared document model; the CSV stays
//! English because it is a data export for a spreadsheet, and the formula
//! guard in [`super::csv_field`] is what matters for safety (OWASP CSV
//! injection).

use std::fmt::Write as _;

use aegis_canvas::{RenderOptions, SvgOptions, scene_to_svg};
use aegis_model::TreeId;

use crate::pages;
use crate::systems::{Scope, SystemView};
use crate::workspace::Workspace;

use super::doc::risk_text;
use super::{ReportContext, csv_field};

/// The risk register as CSV. Time O(threats log threats).
#[must_use]
pub fn risk_register_csv(ws: &Workspace, ctx: &ReportContext) -> String {
    register_csv(ws, ctx, &SystemView::all(), None)
}

pub(super) fn evidence_csv(
    ws: &Workspace,
    ctx: &ReportContext,
    view: &SystemView,
    rows: &[Vec<String>],
) -> String {
    let identity = rows
        .iter()
        .map(|row| format!("{}={:?}", row[0], row[1]))
        .collect::<Vec<_>>()
        .join("; ");
    register_csv(ws, ctx, view, Some(&identity))
}

fn register_csv(
    ws: &Workspace,
    ctx: &ReportContext,
    view: &SystemView,
    identity: Option<&str>,
) -> String {
    let project = ws.project();
    let scope = Scope::new(project, view);
    let names = project.methodology().element_names();
    let mut out = String::new();
    let _ = writeln!(out, "# {}", csv_field(&ctx.watermark()));
    if let Some(identity) = identity {
        let _ = writeln!(out, "# Evidence: {}", csv_field(identity));
    }
    let _ = write!(
        out,
        "{},{},Deciding {},Impact,{},Risk before controls,Risk after controls,Treatment,Goal or claim,ID\r\n",
        names.threat_scenario.singular,
        names.asset.singular,
        names.damage_scenario.singular.to_lowercase(),
        names.feasibility,
    );
    for r in pages::risk_rows(ws) {
        if !scope.shows(|u| Some(u.threat(project.threat_scenario_idx(&r.id)?))) {
            continue;
        }
        let fields = [
            r.threat.as_str(),
            &r.asset,
            &r.damage,
            &r.impact,
            &r.feasibility,
            &risk_text(r.inherent.as_ref()),
            &risk_text(r.residual.as_ref()),
            &r.treatment,
            &r.backing,
            &r.visual_id,
        ];
        let line: Vec<String> = fields.iter().map(|f| csv_field(f)).collect();
        out.push_str(&line.join(","));
        out.push_str("\r\n");
    }
    out
}

/// The SVG of one tree. `None` if the tree does not exist.
#[must_use]
pub fn tree_svg(ws: &Workspace, tree: TreeId, residual: bool) -> Option<String> {
    let scene = crate::view::tree_scene(ws, tree, residual)?;
    Some(scene_to_svg(
        &scene,
        &SvgOptions::light(),
        &RenderOptions::default(),
    ))
}
