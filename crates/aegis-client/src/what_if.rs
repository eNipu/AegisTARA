//! What-if preview (APL-08): what a set of edits would do to the risks,
//! worked out on a copy of the project. Dropping the [`WhatIf`] discards it;
//! applying its ops as one batch is one undo step.

use aegis_model::{Op, ThreatId};

use crate::commands::{Edit, EditError};
use crate::pages;
use crate::report::doc::risk_text;
use crate::workspace::{Origin, Workspace, WorkspaceError};

/// One threat scenario whose risk the edits would change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RiskChange {
    /// The threat.
    pub threat: ThreatId,
    /// `visual id · name`.
    pub name: String,
    /// Risk before controls, now and afterwards.
    pub inherent: (String, String),
    /// Risk after controls, now and afterwards.
    pub residual: (String, String),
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

fn risks(ws: &Workspace) -> Vec<(ThreatId, String, String, String)> {
    pages::risk_rows(ws)
        .into_iter()
        .map(|r| {
            (
                r.id,
                format!("{} · {}", r.visual_id, r.threat),
                risk_text(r.inherent.as_ref()),
                risk_text(r.residual.as_ref()),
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
