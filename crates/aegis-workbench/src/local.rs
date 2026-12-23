//! Edits, undo and redo on a workspace with no server: each change is
//! confirmed locally right after it is applied, so nothing stays pending.

use aegis_client::commands::Edit;
use aegis_client::i18n::Catalog;
use aegis_client::phrase::{Explain as _, Phrase};
use aegis_client::suggest::{TreeSuggestionAction, review_tree};
use aegis_client::workspace::{Origin, Workspace, WorkspaceError};
use aegis_model::{Op, TreeId};

/// The name recorded as the author of local edits: `USER`, else
/// `USERNAME`, else `"local"`.
#[must_use]
pub fn actor() -> String {
    ["USER", "USERNAME"]
        .iter()
        .filter_map(|v| std::env::var(v).ok())
        .find(|v| !v.trim().is_empty())
        .unwrap_or_else(|| "local".to_owned())
}

/// Confirms every pending edit, as a server would.
fn confirm(ws: &mut Workspace) -> Result<(), Phrase> {
    while let Some(s) = ws.next_submission() {
        let last = s.base_seq + s.ops.len() as u64;
        ws.on_accepted(last).map_err(|e| e.phrase())?;
    }
    Ok(())
}

fn done(ws: &mut Workspace, res: Result<(), WorkspaceError>) -> Result<(), Phrase> {
    res.map_err(|e| e.phrase())?;
    confirm(ws)
}

/// Applies a suggestion-branch review action on `tree` and confirms it locally.
///
/// # Errors
///
/// The text of the refused review action or op; the project is left as it was.
pub fn review_tree_suggestions(
    ws: &mut Workspace,
    tree: TreeId,
    action: TreeSuggestionAction,
    actor: &str,
    now_ms: u64,
    words: &Catalog,
) -> Result<bool, Phrase> {
    let edited = review_tree(ws, tree, action, actor, now_ms, words)?;
    if edited {
        confirm(ws)?;
    }
    Ok(edited)
}

/// Applies `edit` as `actor` at `now_ms` and confirms it.
///
/// # Errors
///
/// The text of the refused edit or op; the project is left as it was.
pub fn apply_edit(ws: &mut Workspace, edit: &Edit, actor: &str, now_ms: u64) -> Result<(), Phrase> {
    let ops = edit
        .to_ops(ws.project(), actor, now_ms)
        .map_err(|e| e.phrase())?;
    if ops.is_empty() {
        return Ok(());
    }
    let res = ws.apply(ops, Origin::Edit);
    done(ws, res)
}

/// Applies `ops` as one edit, so one undo takes them all back, and
/// confirms it. No ops change nothing.
///
/// # Errors
///
/// The text of the refused op; the project is left as it was.
pub fn apply_ops(ws: &mut Workspace, ops: Vec<Op>) -> Result<(), Phrase> {
    if ops.is_empty() {
        return Ok(());
    }
    let res = ws.apply(ops, Origin::Edit);
    done(ws, res)
}

/// Undoes the newest edit and confirms it.
///
/// # Errors
///
/// "Nothing to undo" or the text of the refused op.
pub fn undo(ws: &mut Workspace) -> Result<(), Phrase> {
    let res = ws.undo();
    done(ws, res)
}

/// Redoes the newest undone edit and confirms it.
///
/// # Errors
///
/// "Nothing to redo" or the text of the refused op.
pub fn redo(ws: &mut Workspace) -> Result<(), Phrase> {
    let res = ws.redo();
    done(ws, res)
}
