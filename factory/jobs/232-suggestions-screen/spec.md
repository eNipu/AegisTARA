## Title

Review attack-tree suggestions in the GPUI workbench

## Design Reference

- `docs/decisions.md` D44, `docs/requirements.md` FND-05 (pending branches and accepted provenance) and NFR-10 (P7).
- Slint parity reference at `67f893f:crates/aegis-shell/ui/app.slint` lines 2366–2373 and 2602–2666, and `67f893f:crates/aegis-shell/tests/ui.rs` lines 834–928.
- Existing generation and review in `crates/aegis-client/src/suggest.rs`, `crates/aegis-client/src/workspace.rs` and `crates/aegis-client/src/session.rs`. GPUI integration in `crates/aegis-workbench/src/app/tree_tab.rs` and `crates/aegis-workbench/src/app/hosted.rs`.

## Problem & Goal

GPUI users cannot review the existing Gear 1 attack-tree proposals. Restore the workflow in standalone and server projects so analysts can see the proposal, its context and its supporting detail before applying it. P7 business value comes from saving manual tree authoring time while keeping tentative changes out of the committed TARA. Reuse the generator, validated branches, undo stack and server edit path.

## Acceptance Criteria

1. Suggest steps targets the displayed tree and uses the existing gate selection rules. Staging and rejection leave the project snapshot, undo history and pending submissions intact. Wrong-tree and stale item or branch actions have no effect. `cargo test --locked -p aegis-client --lib tree_review`
2. An editable tree tab offers Suggest steps and a tree-scoped review list with labels, kinds and details. Accept and reject are available per item and for all remaining items. Read-only views refuse review actions. `cargo test --locked -p aegis-workbench --test suggestions_view`
3. Accept applies the exact proposed node IDs through existing ops with AI provenance. Accept all is one undo step. Local acceptance confirms normally, and hosted acceptance reaches another session via server sync. If the workspace refuses an apply, the pending items remain available. `cargo test --locked -p aegis-client --lib tree_review`, `cargo test --locked -p aegis-workbench --test suggestions_view`, and `cargo test --locked -p aegis-workbench --test hosted_edit hosted_tree_review`
4. The canvas draws pending nodes and their incoming edges with proposal styling. Selecting a ghost highlights its matching row and cannot edit the ghost or target the committed inspector. Removed proposals vanish from the canvas and clear the ghost highlight. `cargo test --locked -p aegis-workbench --test suggestions_view`

## Out of scope

New suggestion algorithms, model providers, suggestion authoring outside attack trees, snapshot and protocol changes, persistent draft or rejection history, and Slint changes.

## Decisions

- Keep one transient branch per open project and replace it only after successful generation and validation, matching the existing workspace lifecycle.
- Restrict each tab's review controls to its tree and identify actions by item or branch ID so a delayed click cannot apply to a replacement proposal.
- Treat the hosted session as authoritative and mirror branch state independently of the committed revision because staging and rejection are preview-only.
- Keep ghost focus local to the tree tab and retain the last committed-node selection so the inspector and edit commands continue to operate on valid model elements.
