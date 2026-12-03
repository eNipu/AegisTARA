## Title

Edit misuse cases and their threat links

## Design Reference

- `docs/requirements.md:95` (FND-13) and `docs/design/workbench-breakdown.md:35` (element recipe).
- `crates/aegis-model/src/element.rs:159` and `crates/aegis-client/src/commands.rs:3465` define the delivered records, link direction and threat removal.
- `crates/aegis-client/src/view.rs`, `crates/aegis-client/src/table.rs`, `crates/aegis-client/src/relations.rs` and `crates/aegis-workbench/src/app/workbench.rs` own page registration, table cells, link editing and navigation.

## Problem & Goal

Analysts need to capture a misuse case once and trace it to every affected threat scenario. Under P7, the group 3 grid gives analysts a single place to maintain names and descriptions, the Threats link picker makes coverage visible during analysis, and pack visibility lets teams omit an irrelevant page while retaining the same auditable records. The existing ops and undo stack keep corrections reversible.

## Acceptance Criteria

1. A v1 pack can hide the page. Omission keeps it visible and canonical legacy pack bytes stay compatible. True survives canonical pack round-trip. Check with `cargo test --locked -p aegis-model --test misuse_pack --test builtin_pack`.
2. Existing and newly added cases show stable MU IDs, names and optional descriptions on a project-wide page in Assets and threats. Add, rename, set or clear description, and remove use the workspace edit path. Viewers cannot mutate the grid. Check with `cargo test --locked -p aegis-client --test misuse_tables` and `cargo test --locked -p aegis-workbench --test misuse_cases_view`.
3. Threats shows a Misuse cases link column with selectable chips and an existing multi-link picker. One threat can link two cases and one case can link two threats. Unlink removes only the chosen pair. Check with `cargo test --locked -p aegis-client --test relations --test misuse_tables` and `cargo test --locked -p aegis-workbench --test misuse_cases_view`.
4. Removing a case clears its attributes and outgoing links. Removing a threat clears incoming case links. Unlinking or changing an attack tree leaves the case-to-threat links intact. A single undo after each removal restores the pre-edit project digest and the correct records and links. The existing snapshot, op log and split workspace files carry the edited data. Check with `cargo test --locked -p aegis-client --test misuse_cases`.
5. With a hiding pack, both explorer modes and the palette omit the page, direct navigation cannot open it, and threat chips still display and can be edited. The saved records, links and report/XLSX data survive hiding. Check with `cargo test --locked -p aegis-client --test misuse_navigation --test report_configuration` and `cargo test --locked -p aegis-workbench --test misuse_cases_view`.

## Out of scope

Risk formulas, report/XLSX redesign, new project storage formats, and system-specific ownership of misuse cases.

## Decisions

- Use optional boolean `methodology.hide_misuse_cases`, omitted when false, because this job needs one presentation switch and older packs must retain their canonical form.
- Keep the Threats column available when the page is hidden because the pack controls navigation to the page and analysts still need existing trace links.
- Store descriptions in the generic element's `description` text attribute, with blank input clearing it, so existing persistence and undo ops carry the field.
- Show a single project-wide list because a case can link threats across systems.
- Default the Threats link column to visible because tracing impact is the purpose of the column, and use the existing column preferences for user control.
