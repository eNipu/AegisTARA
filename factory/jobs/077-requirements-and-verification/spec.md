## Title

Edit requirements and verifications in the workbench

## Design Reference

- `docs/requirements.md` lines 240–241, TRC-03 and TRC-06.
- `docs/design/workbench-breakdown.md` line 170, traceability screens in workbench tabs.
- `docs/engineering-standards.md` sections 1–2, including P7 and the interaction budget.
- Existing implementation in `crates/aegis-model/src/element.rs`, `crates/aegis-client/src/commands.rs`, `crates/aegis-client/src/traceability.rs`, `crates/aegis-client/src/inspector.rs`, and `crates/aegis-workbench/src/app/trace_tab.rs`.

## Problem & Goal

Analysts need to author cybersecurity requirements and record their verification evidence inside the workbench. The editor lets them maintain trace links while they work. Localized verification choices make evidence consistent across analysts. The component inspector lets reviewers check coverage from the component they are reviewing. A single undo step for each action makes ordinary edits and removals recoverable.

## Acceptance Criteria

1. Client edits create, rename and remove both kinds, use the generic description for requirement text, toggle item allocation using `Choice("yes")` or absence, and set or clear verification method and result. The existing allocation lint recognizes an item-only requirement. Check with `cargo test --locked -p aegis-client --test requirements`.
2. Each removal is one undo step. Removing a requirement clears its outgoing goal, control and component links and removes inbound links from surviving verifications. Removing a verification clears its outgoing requirement links. Both removals clear attributes, descriptions, description translations and external references in the same step. Unlinking keeps both endpoints. Existing removal of a linked goal, control or component clears the link in that edit. Undo each tested removal and compare the entire project with its pre-removal clone. Check with `cargo test --locked -p aegis-client --test requirements`.
3. The component inspector lists exactly the IDs and names of requirements allocated to the selected component, including requirements also allocated to the item. Item-only and other-component requirements are absent, and the field disappears when its last link is removed. Check with `cargo test --locked -p aegis-workbench --test inspector_view component_inspector_lists_allocated_requirements`.
4. Traceability opens a Requirements mode with Requirement and Verification lists. Authoring supports names, multiline requirement text, item allocation and verification method/result. Declared choices display translated pack labels and persist their stable keys. Packs with empty vocabularies allow free text and existing undeclared values remain visible until explicitly changed or cleared. Read-only projects expose the lists without enabled mutation controls. Check with `cargo test --locked -p aegis-workbench --test v3_workbench_ui requirement_editor_fields`.
5. The same screen adds and removes links from requirements to goals, controls and multiple components, and from verifications to multiple requirements. Component allocation and item allocation can coexist. The current links and component inspector follow edits and undo, including after target removal. Check with `cargo test --locked -p aegis-workbench --test v3_workbench_ui requirement_editor_links`.
6. Edits use existing ops and existing snapshot, op log and workspace-file representations for generic elements and attachments. A snapshot round trip retains the edited live content, and the existing report, workbook and matrix tests still pass. Check with `cargo test --locked -p aegis-client --test requirements` and `scripts/ci.sh`.

## Out of scope

- Model, op log, snapshot or workspace-file schema changes, new engine rules, report or XLSX layout changes, and ReqIF changes.
- A separate explorer page, a new trace relation type, standalone editing of external references or description translations, and new verification result semantics.

## Decisions

- Put the editor in a project-wide mode of the existing Traceability tab so analysts can reach independent requirements and verifications even when the graph has a system filter.
- Use the existing inspector property list for allocated requirement IDs and names because TRC-06 calls for a list and a new navigable selection type would touch unrelated screens.
- Edit the source requirement description because the existing report language rules already select stored translations.
- Allow a free-text entry only when its pack vocabulary is empty. Preserve legacy undeclared values on display and keep their lint active so selecting a translated label cannot silently replace stored evidence.
