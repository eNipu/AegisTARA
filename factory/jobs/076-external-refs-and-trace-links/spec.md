## Title

External references on conditions and parties, and on-screen traceability editing

## Design Reference

- `docs/requirements.md:238–239`, TRC-01 and TRC-02.
- `docs/decisions.md:141–145`, D16.
- `docs/engineering-standards.md:27–73`, principles and performance budgets.
- `crates/aegis-model/src/description.rs`, `crates/aegis-model/src/project.rs`, `crates/aegis-model/src/store/wire.rs`, `crates/aegis-model/src/store/workspace.rs`.
- `crates/aegis-client/src/commands.rs`, `crates/aegis-client/src/traceability.rs`, `crates/aegis-workbench/src/app/trace_tab.rs`.

## Problem & Goal

Reviewers need to find the ALM item behind a condition or responsible party, and analysts need to maintain that evidence in the desktop app. Under P7, reuse the existing reference list so those records reach existing exports, reuse the undoable edit pipeline to protect changes, and show derived suspect status so reviewers can confirm links after their source changes. The Traceability tab gives these edits one place without adding another data store or changing the typed links used by the engine.

## Acceptance Criteria

1. Live conditions and parties accept validated references and act as trace endpoints. Missing IDs reject attachments. Existing snapshot and op-log envelopes and workspace files carry the new tagged target kinds, and older data still loads. Project comparison and existing exports identify changes and rows by the actual owner. Check with `cargo test --locked -p aegis-client --test external_refs --test trace_links`.
2. Direct deletion of an attached condition or party fails until attachments are cleared. Condition deletion through the client clears the attachments in the same undo step. Party removal through an explicit operation batch clears attachments before removal and retains the existing responsibility checks. Removing any link endpoint through an existing supported client delete clears its references and incoming and outgoing trace links before removal. Unlinking a typed relationship or tree step keeps attachments on surviving owners. Tree nodes have no independent references. Internal base-link records have no editor. Tests compare a captured pre-delete project against the project after one undo, including refs, trace links and provenance. Check with the command in criterion 1.
3. The Traceability tab supports adding, editing and removing references for each user-visible live owner kind. Invalid input leaves the project unchanged. A successful edit is undoable, and saved rows stay visible in read-only mode. Check with `cargo test --locked -p aegis-workbench --test external_refs_editor`.
4. The Traceability tab supports creating, changing the relation of, confirming and removing a directed trace link. The view displays localized declared relations or the saved key and shows the derived confirmed or suspect state. Self-links and stale endpoints are rejected, read-only mutations are blocked, and undo restores saved state. Check with `cargo test --locked -p aegis-workbench --test trace_links_editor` and `scripts/ci.sh`.

## Out of scope

Connector calls and URL opening, user editing of sync timestamps, trace links on individual tree nodes, editing typed engine relations, new report layouts, and changes to existing snapshot versions or workspace file layout.

## Decisions

- Use `condition` and `party` as additive discriminants in the existing tagged target object, matching their existing review target names.
- Put both editors in the Traceability tab so project, item text and generic element owners can use the same search and edit flow.
- Preserve the sync timestamp for an untouched row. Clear it when a user changes that row's normalized fields because the edited values no longer represent the last sync.
- Let users select declared relation keys or enter a custom valid key because older projects and packs with no declared relations must remain editable. Existing lint reports undeclared keys.
