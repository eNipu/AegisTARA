# EGM codebase-details review: 212-base-inheritance

Reviewer: `egm-codebase-details` (fresh context). Scope: `spec.md`, `plan.json`, `prompts/212a.md` to `212e.md`, checked against the checkout on `master` (d05c2a6). Method: grep and reads of 80 lines or fewer. Cargo was not run.

Result: **2 blocking, 12 non-blocking.**

## Blocking

**B1. 212b step 6: `reset_to_base` "through the workbench's `apply_edit`" will panic in GPUI.**
`apply_edit` is `apply_edit_skipping(edit, None, cx)` (`crates/aegis-workbench/src/app/workbench.rs:1126-1132`). `changed_skipping` then calls `self.inspector.update(...)` whenever the inspector is not the skipped entity (`workbench.rs:1070-1072`). `reset_to_base` already runs inside the inspector's own update, so this second update re-enters the inspector entity and panics. The existing pattern is `InspectorPanel::switch_off` (`crates/aegis-workbench/src/app/inspector.rs:123-147`): call `w.apply_edit_skipping(&edit, Some(me), cx)`, then rebuild its own view from the workbench. Fix the prompt to say this, including that `base` must be recomputed with `base_info` afterwards. Otherwise the `base_inheritance_view` test (`reset_to_base(0)`) panics.

**B2. 212d `added_and_blocked_rows` contradicts itself on row order.**
The prompt says Added and Blocked rows come "in base part order". `base_parts` (212a step 4) orders parts as components with their interfaces, then assets, then threats, then tree nodes. For the 1.2.0 test pack that order is: `Added` interface "Second CAN bus", `Added` component "Gateway MCU", `Added` asset "Diagnostic keys", `Blocked` threat "Deny service of the ECU", `Added` node "Sniff diagnostic traffic", `Blocked` node "Exploit the Wi-Fi stack". The prompt asks for "exactly" a different list (node first, threat last) and also says "in base part order". A builder cannot meet both. Rewrite the expected list in base part order.

## Non-blocking

**N1. 212a step 2: the count of `ItemNode { .. }` literals is wrong.** The prompt says one in `src/library.rs`, five in `tests/library.rs` and two in `tests/library_templates.rs`. The actual sites are: none in `crates/aegis-model/src/library.rs`; three in `crates/aegis-model/tests/library.rs` (lines 15, 26, 221); one in `crates/aegis-model/tests/library_templates.rs` (line 16). No other crate builds `ItemNode` literals. The allow glob `crates/aegis-model/tests/*` covers all of them.

**N2. 212a step 3: reuse the existing rehash aid.** `crates/aegis-model/tests/library.rs:490-500` already has `#[ignore] fn rehash_the_demo_pack`, which rewrites `packs/library-demo.json` through `LibraryPack::rehash`. Tell the builder to run `cargo test -p aegis-model --test library rehash_the_demo_pack -- --ignored` instead of writing a throwaway test. `to_bytes` writes compact JSON (`src/library.rs:912-924`), so the file stays one line.

**N3. 212c `rows_for_each_case`: the expected list is not in the stated order.** The prompt orders "matched rows in base part order", so the asset "ECU firmware" `Update Properties` row comes before the node rows (OBD `Update`, `diag-auth` `Conflict`). The prompt lists it third. State the order explicitly: asset, OBD, diag-auth, then Removed JTAG.

**N4. 212d step 1: `Builder::add` has no starting `inherited` set.** `add(&mut self, node, parent, position)` seeds its stack with `BTreeSet::new()` (`crates/aegis-client/src/library.rs:273-274`). `subtree_ops` takes `inherited: BTreeSet<ConditionId>`, so `add` must also take the starting set (and the starting path from 212a). Say so, and say that `new_tree`, `insert_ops` and `template_tree_ops` pass an empty set.

**N5. 212b step 8: the test has no way to reach the explorer panel.** `Workbench.explorer` is private (`workbench.rs:115`), and no `pub fn explorer()` exists; the only public helper is `explorer_row_count` (used by `tests/explorer_view.rs:53`). `inspector()` does exist (`workbench.rs:685`). Tell the builder to add `pub fn explorer(&self) -> &Entity<ExplorerPanel>` (or an `explorer_base_mark(sel, cx)` helper) in `workbench.rs`, which is in the allow list.

**N6. 212b step 7 says "the 13 messages above"; it lists 14.** There are 8 `inspector-base-*` messages and 6 `base-field-*` messages, and the English list also has 14 strings.

**N7. 212b: resetting a gate to a step is undefined for a gate with children.** `Op::SetTreeNodeKind` takes only "a bare node" (`crates/aegis-model/src/op.rs:335-345`). When the base is a step and the local node is a gate with children, `reset_ops` produces an op the model refuses. Say whether this case returns `EditError::Library` up front or is left to the model error.

**N8. 212a step 6: the tree ID is made inline.** `TreeId::new_v7()` is created inside the `template_tree_ops(...)` call (`crates/aegis-client/src/templates.rs:255-264`). It must move into a variable to build `Selection::TreeNode(tree, node)`. This is trivial but worth one line in the prompt.

**N9. The spec's display key for gates does not match the stored value.** `spec.md` line 44 shows gate keys as `OR`, but `gate_key` stores `or`, `and` and `seq_and`, matching the pack's `gate_serde` snake_case (`crates/aegis-model/src/library.rs:424`). Make it one form.

**N10. 212a `links_round_trip`: the exact file path is known.** Workspace files are `systems/main/<file_stem>.json` (`crates/aegis-model/src/store/workspace.rs:176`), so the test should assert `systems/main/base-links.json`, not "a file `base-links.json`".

**N11. 212d "Read first": the wrong line range for checking conditions.** `crates/aegis-client/tests/system_templates.rs` lines 300-345 hold the undo, remove-system and remove-condition tests. The tests that check which conditions an interface or step needs are `answers_switch_branches`, lines 246-294, together with the helpers `condition_by_name` and `excluded_*` at lines 67-93.

**N12. Capacity is not stated.** All base links share one kind cap, `MAX_ELEMENTS_PER_KIND = 10_000` (`crates/aegis-model/src/element.rs:22`). Links "removed here" are never deleted. A maximum-size template (up to 64 threats with trees of up to 256 nodes, plus up to 32 components with 32 interfaces each; `src/library.rs:63-80`) can exceed the cap on its own. The derive then fails with a model error. The spec should say that this is the intended behaviour.

## Checked and correct

- `element.rs`: `KindDef` has 8 fields (136-154), `KINDS` (241), `ALL` (253), `def` (271), `is_key` and `is_attribute_text` (984-998), and `MAX_ELEMENT_ATTRIBUTES = 32`. The prefix `BL` and stem `base-links` collide with no row and no `VisualPrefix` (`id.rs:1180-1195`). Nothing outside `element.rs` matches `ElementKind` exhaustively, and no GUI code lists generic kinds.
- `Op::AddElement`, `RenameElement`, `RemoveElement` (no provenance; "Refused while it has any attribute or link") and `SetElementAttribute` (`op.rs:1323-1357`). Every op line given in 212b (314 … 1218) is correct.
- `library.rs` (model): `ItemNode` (158-180, `deny_unknown_fields`), `is_template_key` and `check_template_key` (560-575), `MAX_TEMPLATE_KEY_CHARS = 24`, `check_tree` (742-790), `LibraryPack::new` returning `Result` (820), and accessors `rehash`, `to_bytes`, `builtin_demo`, `items`, `item_by_id`, `id`, `title`, `pack_version`, `license` and `sources` (891-990).
- Demo pack: `ecu-base` has the 10 nodes in pre-order with the labels, gates and index paths used in the tests. `ecu-template` has 1 component, 5 interfaces, 2 assets and 1 threat (`tampering`, tree `ecu-base`), and properties `integrity,authenticity`. The demo hash is pinned nowhere else.
- `templates.rs`: `TEMPLATE_KEY` and `TEMPLATE_VERSION_KEY` (24-27), `switch_attribute_key` (36-46), `derive_ops` (77-267, which already builds the components and assets maps) and `template_of` (345-354).
- `library.rs` (client): `Builder` (160-178), `Builder::new` taking `&InsertOptions`, `add` (273-329), the seeding of `used` and `count` in `insert_ops` (418-428), `new_tree` (475-525) and `template_tree_ops` (538-561, called only from `templates.rs`).
- `commands.rs`: `RemoveTreeNode` (814), `InsertLibraryItem` and `DeriveSystem` (821-842), `EditError` (1212), `RemoveSystem` (2582-2610) and the `to_ops` arms (3416-3427). `Edit` derives `Clone, Debug, PartialEq, Eq`, so `BaseField` and `Arc<LibraryPack>` fit. Hosted edits run `to_ops` locally (`hosted.rs:324`).
- `Selection` derives `Hash` and has `TreeNode(TreeId, NodeId)` (`view.rs:733-767`). The model accessors and methodology `*_key` functions are at the stated lines. `PropertySet::iter` is at `asset.rs:126`, and `Provenance::actor` and `timestamp_ms` are at `provenance.rs:221` and `238`.
- Workbench: `library` field and default (161, 379), `show_rows` (754), Item tab creation and refresh (886, 1027), `apply_edit_skipping` (1100), `derive_system` (1806), `integration_strip` (1840-1866) and `item_tab` (1869). No `library()`, `template_name` or `set_library` exists yet. In `panels.rs`, `row` is at 133 with the link mark at 201, `ink_muted` exists in `Tokens`, and the only call site is at 239. In `item_tab.rs`, `IntegrationStrip` is at 29, `set_integration` and `toggle_integration` are at 152-190 (using `apply_edit_skipping(Some(me))`), and `render` is at 261.
- Locales: `crates/aegis-client/locales/{en,ja,pseudo}/main.ftl` exist, and no `inspector-base-*`, `base-field-*` or `item-review-*` id is taken yet. `tests/read_only.rs` and `tests/system_templates_view.rs` (174 lines) exist. Lessons L11, L24, L27 and L30 exist.
- Each `plan.json` allow list covers the files its prompt edits. The tests named in `checks` exist or are created by that slice.
