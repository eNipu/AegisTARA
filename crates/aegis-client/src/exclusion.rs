//! Human-readable applicability exclusion reasons and condition-switch toasts.

use std::collections::BTreeSet;

use aegis_model::{
    AssumptionId, ConditionId, Methodology, ModelError, NodeId, Op, Project, Reason, RiskLevel,
    ThreatId, TreeId,
};

use crate::i18n::{Catalog, Language};
use crate::inspector::reason_target;
use crate::pages;
use crate::table;
use crate::view::Selection;
use crate::workspace::Workspace;

/// Risks named one by one in a condition-switch toast; the rest are counted.
const MAX_TOAST_RISKS: usize = 3;

fn named_target(project: &Project, sel: Selection) -> String {
    let vis = pages::selection_visual_id(project, sel);
    let label = table::selection_label(project, sel);
    let vis = vis.trim();
    let label = label.trim();
    match (vis.is_empty(), label.is_empty()) {
        (true, true) => String::new(),
        (false, true) => vis.to_owned(),
        (true, false) => label.to_owned(),
        (false, false) => format!("{vis} {label}"),
    }
}

fn dotted_item(vis: &str, label: &str) -> String {
    let vis = vis.trim();
    let label = label.trim();
    match (vis.is_empty(), label.is_empty()) {
        (true, true) => String::new(),
        (false, true) => vis.to_owned(),
        (true, false) => label.to_owned(),
        (false, false) => format!("{vis} · {label}"),
    }
}

/// Returns `true` when `threat`'s inherent (or `residual`) risk is not
/// applicable because the threat or its attack tree is excluded.
pub(crate) fn threat_risk_not_applicable(ws: &Workspace, threat: ThreatId, residual: bool) -> bool {
    let res = if residual {
        ws.cache().evaluate_residual_risk(ws.project(), threat)
    } else {
        ws.cache().evaluate_risk(ws.project(), threat)
    };
    matches!(
        res,
        Err(ModelError::ThreatNotApplicable(_) | ModelError::TreeNotApplicable(_))
    )
}

/// Pairs `(item, reasons_text)` for every excluded element and every excluded
/// attack-tree leaf step in `project`.
#[must_use]
pub fn excluded_entries(project: &Project) -> Vec<(String, String)> {
    excluded_entries_in(project, &crate::i18n::english())
}

/// [`excluded_entries`] with the reasons in the language of `words`.
#[must_use]
pub fn excluded_entries_in(project: &Project, words: &Catalog) -> Vec<(String, String)> {
    let app = project.applicability();
    let mut out = Vec::new();
    for (eref, reasons) in app.excluded_elements() {
        if let Some(sel) = reason_target(Reason::OwnerExcluded(eref)) {
            let vis = pages::selection_visual_id(project, sel);
            let label = table::selection_label(project, sel);
            out.push((
                dotted_item(&vis, &label),
                reasons_text_in(project, reasons, words),
            ));
        }
    }
    for (tree_id, node_id, reasons) in app.excluded_nodes() {
        if let Some(tidx) = project.attack_tree_idx(&tree_id)
            && let Some(tree) = project.attack_tree(tidx)
            && let Some(nidx) = tree.idx_of(&node_id)
            && let Some(node) = tree.get(nidx)
            && node.gate_kind().is_none()
        {
            let tree_vis = project.attack_tree_visual_id(tidx).unwrap_or_default();
            out.push((
                dotted_item(&tree_vis, node.label()),
                reasons_text_in(project, reasons, words),
            ));
        }
    }
    out
}

/// Human-readable exclusion reasons for an element or tree node, joined by `"; "`.
#[must_use]
pub fn reasons_text(project: &Project, reasons: &[Reason]) -> String {
    reasons_text_in(project, reasons, &crate::i18n::english())
}

/// [`reasons_text`] in the language of `words`.
#[must_use]
pub fn reasons_text_in(project: &Project, reasons: &[Reason], words: &Catalog) -> String {
    let m = project.methodology();
    let lang = words.language().code();
    // `named` when the element has a name or number to show, else `plain`.
    let about = |target: Option<Selection>, plain: &str, named: &str| match target
        .map(|sel| named_target(project, sel))
    {
        Some(who) if !who.is_empty() => words.tr_with(named, &[("name", &who)]),
        _ => words.tr(plain),
    };
    reasons
        .iter()
        .map(|&reason| match reason {
            Reason::ConditionOff(id) => about(
                Some(Selection::Condition(id)),
                "excluded-needs-condition",
                "excluded-needs",
            ),
            Reason::AssumptionHolds(id) => about(
                Some(Selection::Assumption(id)),
                "excluded-assumption",
                "excluded-assumption-named",
            ),
            Reason::OwnerExcluded(_) => about(
                reason_target(reason),
                "excluded-owner",
                "excluded-owner-named",
            ),
            Reason::ViaExcluded(_) => {
                about(reason_target(reason), "excluded-via", "excluded-via-named")
            }
            Reason::OutsideProfile { factor, level } => {
                let f = m.feasibility_factor_label_for_lang(factor, lang);
                let l = m.factor_level_label_for_lang(factor, level, lang);
                words.tr_with(
                    "excluded-profile",
                    &[
                        ("factor", f.unwrap_or("factor")),
                        ("level", l.unwrap_or("level")),
                    ],
                )
            }
            Reason::AttackerType(t) => words.tr_with(
                "excluded-attacker-type",
                &[(
                    "name",
                    m.attacker_type_label_for_lang(t, lang).unwrap_or("?"),
                )],
            ),
            Reason::Scalability => words.tr("excluded-scalability"),
            Reason::AllPathsExcluded => words.tr("excluded-all-paths"),
            _ => words.tr("excluded-other"),
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// Residual risk state of a threat for before/after comparison on a condition switch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RiskState {
    /// No residual risk level could be computed.
    Unrated,
    /// A rated residual risk level.
    Level(RiskLevel),
    /// The threat or its attack tree is excluded by applicability.
    NotApplicable,
}

#[derive(Clone, Copy, Debug)]
enum SwitchTarget {
    Condition(ConditionId),
    Assumption(AssumptionId),
    AttackFilter,
}

/// Pre-edit snapshot for a condition or assumption switch, used to build the post-edit undo toast.
#[derive(Clone, Debug)]
pub struct ConditionSnapshot {
    target: SwitchTarget,
    excluded_steps: BTreeSet<(TreeId, NodeId)>,
    risks: Vec<(ThreatId, RiskState)>,
}

fn excluded_leaf_steps(project: &Project) -> BTreeSet<(TreeId, NodeId)> {
    project
        .applicability()
        .excluded_nodes()
        .filter(|&(tree_id, node_id, _)| {
            project
                .attack_tree_idx(&tree_id)
                .and_then(|ti| project.attack_tree(ti))
                .and_then(|t| t.idx_of(&node_id).and_then(|ni| t.get(ni)))
                .is_some_and(|n| n.gate_kind().is_none())
        })
        .map(|(tree_id, node_id, _)| (tree_id, node_id))
        .collect()
}

fn risk_state(ws: &Workspace, tid: ThreatId) -> RiskState {
    match ws.cache().evaluate_residual_risk(ws.project(), tid) {
        Ok(r) => r.max_risk().map_or(RiskState::Unrated, RiskState::Level),
        Err(ModelError::ThreatNotApplicable(_) | ModelError::TreeNotApplicable(_)) => {
            RiskState::NotApplicable
        }
        Err(_) => RiskState::Unrated,
    }
}

/// The plural ending of an English noun after the count `n`.
pub(crate) fn plural_s(n: &str) -> &'static str {
    if n == "1" { "" } else { "s" }
}

/// The first few of `changes` (ID, name, level before, level after) in
/// words; the rest are counted.
pub(crate) fn risk_changes(changes: &[(&str, &str, String, String)], words: &Catalog) -> String {
    let separator = match words.language() {
        Language::Ja => "、",
        Language::En | Language::Pseudo => ", ",
    };
    let details = changes
        .iter()
        .take(MAX_TOAST_RISKS)
        .map(|(id, name, before, after)| {
            words.tr_with(
                "toast-risk",
                &[
                    ("id", id),
                    ("name", name),
                    ("before", before),
                    ("after", after),
                ],
            )
        })
        .collect::<Vec<_>>()
        .join(separator);
    match changes.len().saturating_sub(MAX_TOAST_RISKS) {
        0 => details,
        more => words.tr_with(
            "toast-risks-more",
            &[("details", &details), ("n", &more.to_string())],
        ),
    }
}

fn risk_label(m: &Methodology, state: RiskState, words: &Catalog) -> String {
    let label = match state {
        RiskState::Level(level) => m.risk_level_label_for_lang(level, words.language().code()),
        RiskState::Unrated => None,
        RiskState::NotApplicable => return words.tr("toast-not-applicable"),
    };
    label.map_or_else(|| words.tr("toast-unrated"), str::to_owned)
}

fn switch_lead(p: &Project, target: SwitchTarget, words: &Catalog) -> String {
    match target {
        SwitchTarget::Condition(id) => match p.condition_idx(&id).and_then(|i| p.condition(i)) {
            Some(c) => {
                let who = named_target(p, Selection::Condition(id));
                let id = if c.present() {
                    "toast-condition-on"
                } else {
                    "toast-condition-off"
                };
                words.tr_with(id, &[("name", &who)])
            }
            None => words.tr("toast-condition"),
        },
        SwitchTarget::Assumption(id) => match p.assumption_idx(&id).and_then(|i| p.assumption(i)) {
            Some(a) => {
                let who = named_target(p, Selection::Assumption(id));
                let id = if a.holds() {
                    "toast-assumption-holds"
                } else {
                    "toast-assumption-fails"
                };
                words.tr_with(id, &[("name", &who)])
            }
            None => words.tr("toast-assumption"),
        },
        SwitchTarget::AttackFilter => words.tr(if p.attack_filter().is_default() {
            "toast-profile-reset"
        } else {
            "toast-profile"
        }),
    }
}

impl ConditionSnapshot {
    /// Captures excluded steps and threat risks before a condition or assumption switch.
    #[must_use]
    pub fn capture(ws: &Workspace, ops: &[Op]) -> Option<Self> {
        let target = ops.iter().find_map(|op| match op {
            Op::SetConditionPresent { id, .. } => Some(SwitchTarget::Condition(*id)),
            Op::SetAssumptionHolds { id, .. } => Some(SwitchTarget::Assumption(*id)),
            Op::SetAttackFilter { .. } => Some(SwitchTarget::AttackFilter),
            _ => None,
        })?;
        let project = ws.project();
        let excluded_steps = excluded_leaf_steps(project);
        let risks = project
            .threat_scenarios()
            .map(|(_, tid, _)| (tid, risk_state(ws, tid)))
            .collect();
        Some(Self {
            target,
            excluded_steps,
            risks,
        })
    }

    /// Formats the post-apply toast describing how many steps were excluded or
    /// included and which threat risks moved.
    #[must_use]
    pub fn toast(&self, ws: &Workspace) -> String {
        self.toast_in(ws, &crate::i18n::english())
    }

    /// [`toast`](Self::toast) in the language of `words`.
    #[must_use]
    pub fn toast_in(&self, ws: &Workspace, words: &Catalog) -> String {
        let project = ws.project();
        let m = project.methodology();
        let lead = switch_lead(project, self.target, words);

        let after_steps = excluded_leaf_steps(project);
        let excluded = after_steps.difference(&self.excluded_steps).count();
        let included = self.excluded_steps.difference(&after_steps).count();
        let mut moved: Vec<(String, String, RiskState, RiskState)> = Vec::new();
        for &(tid, before) in &self.risks {
            let after = risk_state(ws, tid);
            if before != after {
                let idx = project.threat_scenario_idx(&tid);
                let vis = idx
                    .and_then(|i| project.threat_scenario_visual_id(i))
                    .unwrap_or_default();
                let name = idx
                    .and_then(|i| project.threat_scenario(i))
                    .map_or("", aegis_model::ThreatScenario::name)
                    .to_owned();
                moved.push((vis, name, before, after));
            }
        }
        moved.sort_by(|a, b| a.0.cmp(&b.0));

        let (excluded, included) = (excluded.to_string(), included.to_string());
        let mut args = vec![
            ("lead", lead.as_str()),
            ("excluded", excluded.as_str()),
            ("included", included.as_str()),
            ("s", plural_s(&excluded)),
        ];
        if moved.is_empty() {
            return words.tr_with("toast-excluded", &args);
        }
        let changes: Vec<_> = moved
            .iter()
            .map(|(vis, name, before, after)| {
                let (before, after) = (risk_label(m, *before, words), risk_label(m, *after, words));
                (vis.as_str(), name.as_str(), before, after)
            })
            .collect();
        let risks = moved.len().to_string();
        let details = risk_changes(&changes, words);
        args.extend([
            ("risks", risks.as_str()),
            ("r", plural_s(&risks)),
            ("details", details.as_str()),
        ]);
        words.tr_with("toast-excluded-moved", &args)
    }
}
