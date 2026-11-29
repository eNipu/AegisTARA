# Build 211b

Commit: 96642b856e74d4c04b472d0727a707b7c0056852 Make a system from a library system template in one undo step (211b)

Files:
- crates/aegis-client/src/templates.rs (new)
- crates/aegis-client/src/lib.rs
- crates/aegis-client/src/library.rs
- crates/aegis-client/src/commands.rs
- crates/aegis-client/tests/system_templates.rs (new)

Done when:
1. `cargo test --locked -p aegis-client --test system_templates`: 9 passed, 0 failed.
2. `cargo test --locked -p aegis-client --test library_insert`: 13 passed, 0 failed (unchanged behaviour).
- `cargo fmt --all`: clean. `scripts/ci.sh crates/aegis-client`: fmt, clippy and test ok.

Notes:
- library.rs: `Builder::new` and two shared helpers, `tree_item` (lookup plus the System-kind refusal) and `new_tree` (the old `NewTree` branch). `insert_ops` and `template_tree_ops` both call them, so the tree-building code is not copied. `Builder.needs` is `None` for `insert_ops`, and `Builder::mapped` then returns an empty set, so a library insert pushes no `NeedCondition` or `NeedStepCondition` (checked by `library_insert_ignores_needs`). The stack in `Builder::add` now carries the inherited condition set. A step gets one `NeedStepCondition` per condition in (inherited ∪ own), in `ConditionId` order (BTreeSet), right after its `AddTreeNode`. The root's `needs` become tree-level `NeedCondition`s right after `AddAttackTree`. They are not also pushed onto the root's children as step conditions.
- The prompt says to "keep the threat lookup in insert_ops only and move it before the shared builder call". `insert_ops` had no threat lookup in the `NewTree` branch, so there was nothing to move. I added none, which keeps `insert_ops` behaving exactly as before.
- The prompt's fallback test uses `Edit::SetElementAttribute`, but no such Edit variant exists. Only `Op::SetElementAttribute` does. The test applies that op directly with `Workspace::apply`, and I did not add a new Edit variant, to keep the scope as written.
- derive_ops checks the condition name and description lengths (more than 256 chars gives `Library`) before it pushes any op. Pack keys named in error messages are cut to 64 chars (L33). A template asset or threat that names an unknown component or asset gives a `Library` error, and so does a `tree` id missing from the pack.
- `Edit::RemoveCondition` first clears every `ip-*` Text attribute on a System element whose value equals the condition ID, so the inverse can restore it (L30).
- Diff: 201 source lines changed in existing files plus the new templates.rs (about 330 lines with docs). The prompt sets no `max_lines`.

NEXT: reviewer
