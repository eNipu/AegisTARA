//! What-if preview (APL-08): what a set of edits would do to the risks,
//! worked out on a copy of the project. Dropping the [`WhatIf`] discards it;
//! applying its ops as one batch is one undo step.

use aegis_model::{AssumptionId, ConditionId, ControlId, ControlStatus, Op, ThreatId};

use crate::commands::{Edit, EditError};
use crate::pages;
use crate::view::RiskView;
use crate::workspace::{Origin, Workspace, WorkspaceError};

/// One threat scenario whose risk the edits would change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RiskChange {
    /// The threat.
    pub threat: ThreatId,
    /// `visual id · name`.
    pub name: String,
    /// Risk before controls, now and afterwards. `None` is not rated.
    pub inherent: (Option<RiskView>, Option<RiskView>),
    /// Risk after controls, now and afterwards. `None` is not rated.
    pub residual: (Option<RiskView>, Option<RiskView>),
}

/// The outcome of a preview.
#[derive(Clone, Debug, PartialEq)]
pub struct WhatIf {
    /// The batch that applies the edits.
    pub ops: Vec<Op>,
    /// The threats whose risk changes, in project order. A threat the edits
    /// add or remove is not listed.
    pub changes: Vec<RiskChange>,
}

/// Why the edits cannot be previewed.
#[derive(Debug, thiserror::Error)]
pub enum WhatIfError {
    /// An edit cannot be made on this project.
    #[error(transparent)]
    Edit(#[from] EditError),
    /// The project refuses the batch.
    #[error(transparent)]
    Apply(#[from] WorkspaceError),
}

type Risks = (ThreatId, String, Option<RiskView>, Option<RiskView>);

fn risks(ws: &Workspace) -> Vec<Risks> {
    pages::risk_rows(ws)
        .into_iter()
        .map(|r| {
            (
                r.id,
                format!("{} · {}", r.visual_id, r.threat),
                r.inherent,
                r.residual,
            )
        })
        .collect()
}

/// What switching the condition `id` off would do; `None` when the project has
/// no such condition, it is off already, or the edit cannot be previewed.
#[must_use]
pub fn if_condition_off(ws: &Workspace, id: aegis_model::ConditionId) -> Option<WhatIf> {
    let project = ws.project();
    let condition = project.condition(project.condition_idx(&id)?)?;
    if !condition.present() {
        return None;
    }
    let edit = Edit::SetConditionPresent {
        condition: id,
        present: false,
    };
    preview(ws, &[edit], "what-if", 0).ok()
}

/// One change a user can try on the what-if screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// The assumption holds (`true`) or not.
    Assumption(AssumptionId, bool),
    /// The condition is set to present (`true`) or not.
    Condition(ConditionId, bool),
    /// The control gets this status.
    Control(ControlId, ControlStatus),
}

impl Pick {
    /// The edit that makes the change.
    #[must_use]
    pub fn edit(self) -> Edit {
        match self {
            Pick::Assumption(assumption, holds) => Edit::SetAssumptionHolds { assumption, holds },
            Pick::Condition(condition, present) => Edit::SetConditionPresent { condition, present },
            Pick::Control(control, status) => Edit::SetControlStatus { control, status },
        }
    }

    /// Whether two picks change the same element.
    #[must_use]
    pub fn same_target(self, other: Pick) -> bool {
        match (self, other) {
            (Pick::Assumption(a, _), Pick::Assumption(b, _)) => a == b,
            (Pick::Condition(a, _), Pick::Condition(b, _)) => a == b,
            (Pick::Control(a, _), Pick::Control(b, _)) => a == b,
            _ => false,
        }
    }
}

/// One element that can be changed, with the states it can have.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    /// `visual id · name` of the assumption, condition or control.
    pub name: String,
    /// The state it has now.
    pub current: Pick,
    /// Every state it can have, the current one included.
    pub options: Vec<Pick>,
}

impl Choice {
    /// Whether `pick` would change this element.
    #[must_use]
    pub fn offers(&self, pick: Pick) -> bool {
        pick != self.current && self.options.contains(&pick)
    }
}

/// Every assumption, then every condition, then every control.
/// Time O(assumptions + conditions + controls).
#[must_use]
pub fn choices(ws: &Workspace) -> Vec<Choice> {
    let project = ws.project();
    let name = |id: Option<String>, name: &str| format!("{} · {name}", id.unwrap_or_default());
    let assumptions = project.assumptions().map(|(idx, id, a)| Choice {
        name: name(project.assumption_visual_id(idx), a.name()),
        current: Pick::Assumption(id, a.holds()),
        options: [true, false].map(|on| Pick::Assumption(id, on)).to_vec(),
    });
    let conditions = project.conditions().map(|(idx, id, c)| Choice {
        name: name(project.condition_visual_id(idx), c.name()),
        current: Pick::Condition(id, c.present()),
        options: [true, false].map(|on| Pick::Condition(id, on)).to_vec(),
    });
    let controls = project.security_controls().map(|(idx, id, c)| Choice {
        name: name(project.security_control_visual_id(idx), c.name()),
        current: Pick::Control(id, c.status()),
        options: ControlStatus::ALL.map(|s| Pick::Control(id, s)).to_vec(),
    });
    assumptions.chain(conditions).chain(controls).collect()
}

/// Previews `edits`, each built on the result of the ones before it. `ws` is
/// not changed. Time O(project size) for the copy and both evaluations.
///
/// # Errors
///
/// An edit that cannot be made, or a batch the project refuses.
pub fn preview(
    ws: &Workspace,
    edits: &[Edit],
    actor: &str,
    now_ms: u64,
) -> Result<WhatIf, WhatIfError> {
    let mut copy = Workspace::new(ws.project().clone(), 0);
    let mut ops = Vec::new();
    for edit in edits {
        let step = edit.to_ops(copy.project(), actor, now_ms)?;
        if !step.is_empty() {
            copy.apply(step.clone(), Origin::Edit)?;
            ops.extend(step);
        }
    }
    // One batch on the real project must be accepted too (its size limit).
    if !ops.is_empty() {
        Workspace::new(ws.project().clone(), 0).apply(ops.clone(), Origin::Edit)?;
    }
    let before: std::collections::HashMap<_, _> = risks(ws)
        .into_iter()
        .map(|(id, _, inherent, residual)| (id, (inherent, residual)))
        .collect();
    let changes = risks(&copy)
        .into_iter()
        .filter_map(|(threat, name, inherent, residual)| {
            let (old_inherent, old_residual) = before.get(&threat)?;
            (*old_inherent != inherent || *old_residual != residual).then(|| RiskChange {
                threat,
                name,
                inherent: (old_inherent.clone(), inherent),
                residual: (old_residual.clone(), residual),
            })
        })
        .collect();
    Ok(WhatIf { ops, changes })
}
