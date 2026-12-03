## Title

Complete base inheritance in the workbench

## Design Reference

- `docs/requirements.md:259–266` (LIB-01 and LIB-04, with LIB-05 from job 087 as library context).
- `docs/decisions.md` D23 and D39. Job 212's implementation is in `crates/aegis-client/src/base.rs` and `crates/aegis-workbench/src/app/item_tab.rs`.
- `docs/engineering-standards.md` sections 1 and 2.

## Problem & Goal

Analysts need to review new base packs, restore omitted material, and keep a usable system after ending inheritance. P7 business value: pack loading and review make catalog changes actionable, targeted restoration saves manual reconstruction, Detach makes a system portable, and consistent marks let analysts and report readers identify inherited material worth checking. Reuse the current edit, undo, pack, and export pipelines.

## Acceptance Criteria

1. A native Base folder lists the active pack's system templates and loads a validated local replacement. Loading v2 for a system pinned to v1 opens the existing review through the normal refresh path and changes no project data. Cancel, corrupt, and oversized input leave the active pack and project intact. Check with `cargo test --locked -p aegis-workbench --test base_review_view`.
2. Apply admits new integration answers with pack defaults, threats with live or selected new assets and optional trees, interfaces on new components, and multiple branches in one tree in correct sibling order. Ineligible rows remain blocked and disappear after applying that version. Apply, undo and redo are atomic. Check with `cargo test --locked -p aegis-client --test base_review_added`.
3. Detach leaves materialized content, membership, conditions and applicability intact and removes the pin, answer references and base links. Derive into an existing unpinned system keeps its identity and local content. Re-derive is available after Detach and uses the same additive rule. Undo restores the prior state. Check with `cargo test --locked -p aegis-client --test base_links` and `cargo test --locked -p aegis-workbench --test base_inheritance_view`.
4. The Base folder offers to re-add missing system parts, and the tree inspector offers Reset to base for removed steps. Reset of a selected local-only leaf removes it via the existing tree edit. Re-add uses the pinned pack and dependency checks and replaces dead link targets. Failed actions leave the project intact. Check with `cargo test --locked -p aegis-client --test base_structure` and `cargo test --locked -p aegis-workbench --test base_inheritance_view`.
5. Explorer folders show inherited and overridden counts for their scoped contents even when collapsed. The tree and item schematic canvases and the configured report and XLSX workbook show the same status on applicable entries. Scope, active profile, ordering and evaluation are preserved. Check with `cargo test --locked -p aegis-client --test base_outputs` and `cargo test --locked -p aegis-workbench --test base_inheritance_view`.

## Out of scope

Server publishing, pack downloads or installation, persistent pack selection, changing pack or project formats, implicit name-based merging, bulk removal of local tree branches, and changes to risk calculation.

## Decisions

- A pack load is session-local and deliberate. Versions are opaque catalog labels, so use a different explicit version for comparison and show both labels before Apply.
- New switch keys without an answer reference receive the pack default on Apply because dependent parts need usable applicability answers. Stale answer references block dependent additions. A blocked or skipped row is considered again only on a different version.
- Existing-system derivation adds a fresh set of base material and preserves local objects, including after Detach, because name matching could associate unrelated objects. The action says it adds copies and requires explicit template selection.
- Removal uses existing per-kind edits and retains a missing-target base link for an explicit re-add with the exact pinned pack. Restore uses fresh IDs and the existing ops because an explicit re-add recreates base content and undo remains the way to recover the prior local object.
- A local-only leaf in an inherited tree may be reset individually. Shared or non-leaf nodes are excluded from this reset to avoid removing more than the chosen step.
- Put marks in a scoped Base inheritance appendix and worksheet so existing report columns, workbook counts and import consumers keep their schema. Include stable visual identity and a deterministic order.
