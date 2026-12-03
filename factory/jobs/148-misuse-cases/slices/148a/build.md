# Build 148-misuse-cases / 148a

## Rework 1
Commit: pending Taktfab auto-commit — Register misuse cases and expose undoable threat links (148a)
Files:
- crates/aegis-model/src/methodology/mod.rs
- crates/aegis-model/src/methodology/pack.rs
- crates/aegis-model/src/methodology/catalog.rs
- crates/aegis-model/src/error.rs
- crates/aegis-model/benches/store_memory.rs
- crates/aegis-model/tests/builtin_pack.rs
- crates/aegis-model/tests/common/mod.rs
- crates/aegis-model/tests/pack_properties.rs
- crates/aegis-model/tests/store_limits.rs
- crates/aegis-model/tests/misuse_pack.rs
- crates/aegis-client/src/view.rs
- crates/aegis-client/src/pages.rs
- crates/aegis-client/src/session.rs
- crates/aegis-client/src/commands.rs
- crates/aegis-client/src/relations.rs
- crates/aegis-client/src/picker.rs
- crates/aegis-client/src/table.rs
- crates/aegis-client/src/grid/edit.rs
- crates/aegis-client/src/inspector.rs
- crates/aegis-client/src/systems.rs
- crates/aegis-client/src/undo_label.rs
- crates/aegis-client/src/traceability.rs
- crates/aegis-client/src/figures.rs
- crates/aegis-client/src/item_text.rs
- crates/aegis-workbench/src/app/workbench.rs
- crates/aegis-client/tests/configuration.rs
- crates/aegis-client/tests/process_map.rs
- crates/aegis-client/tests/table_features.rs
- crates/aegis-client/tests/relations.rs
- crates/aegis-client/tests/misuse_cases.rs

Done when:
1. Canonical legacy packs still match and only a boolean can enable hiding — `cargo test --locked -p aegis-model --test misuse_pack --test builtin_pack` (delegated to Taktfab harness)
2. Group 3 page metadata, process count and clause refs respect the pack — `cargo test --locked -p aegis-client --test configuration --test process_map` (delegated to Taktfab harness)
3. Workspace edit, undo and persistence tests cover both linked endpoints and tree unlink — `cargo test --locked -p aegis-client --test misuse_cases --test relations --test report_configuration` (delegated to Taktfab harness)
4. Registry links agree with independently derived model links and remain available to reports — verified in `crates/aegis-client/tests/relations.rs` (delegated to Taktfab harness)

Notes:
- Running in Taktfab's file-edit harness (no shell execution); Taktfab formats, creates the unsigned commit, and runs `factory/verify.py`.
- `review.rs` already maps `selection_element_ref(Selection::MisuseCase(id)) -> ElementRef::Element(id)` into `ReviewTarget::Element(ElementRef::Element(id))` and keeps `selection_for_target(ReviewTarget::Element(ElementRef::Element(_)))` returning `None`.

NEXT: reviewer

## Rework (1.2)

148a pending NEXT: reviewer
[138 tool calls]

## Rework 2
Blocked on out-of-scope test file:
- `scripts/ci.sh crates/aegis-model crates/aegis-client crates/aegis-workbench` failed in `aegis-client` test `shared_blocks_page_table_and_description_select_the_shared_step` at `crates/aegis-client/tests/shared_steps.rs:937`, which asserts `assert_eq!(Page::SharedBlocks.index(), 9);`.
- Per Do item 2, `Page::MisuseCases` must be inserted directly after `Page::Threats` in `Page::ALL`, which shifts `Page::SharedBlocks.index()` from `9` to `10` (all other `aegis-model`, `aegis-workbench`, and targeted `aegis-client` tests passed).
- `crates/aegis-client/tests/shared_steps.rs` is not in the slice 148a allow-list, so it cannot be edited without violating the `Do not` file scope.
- Please add `crates/aegis-client/tests/shared_steps.rs` (and check whether any other `aegis-client` tests alphabetically after `shared_steps.rs` assert hardcoded `Page::*.index()` positions) to the 148a allow-list.

NEXT: planner
