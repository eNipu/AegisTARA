# 212b build

Commit: cdae774539b5da83c00fe8714760ad794b95c307 Write base links when a system is made from a template (212b)

Files:
- crates/aegis-client/src/base.rs (link_ops, remove_link_ops, remove_links_ops)
- crates/aegis-client/src/library.rs (Builder.parts, add(path, inherited), new_tree root part, template_tree_ops returns parts; `pub(crate) type NodeParts`)
- crates/aegis-client/src/templates.rs (interface/threat maps, tree ID as `let tree`, base links appended, module doc)
- crates/aegis-client/src/commands.rs (RemoveSystem removes the system's links)
- crates/aegis-client/tests/base_links.rs (new, 5 tests)

Done when:
1. `cargo test --locked -p aegis-client --test base_links` -> 5 passed.
2. `cargo test --locked -p aegis-client --test base_parts --test system_templates --test library_insert` -> 4, 9, 13 passed.
- `cargo fmt --all` clean; `scripts/ci.sh crates/aegis-client` -> all steps passed.

Notes:
- Source lines changed (without tests): 188 added, 21 removed, under the 300 cap.
- Added `pub(crate) type NodeParts = Vec<(String, NodeId)>` in library.rs; clippy `type_complexity` refused the tuple return type otherwise.
- `link_ops` returns `EditError::Library("a base part has no name")` if a part lacks a Name value; `base_parts` never produces one for the demo pack, but AddElement would refuse an empty name anyway.
- `remove_link_ops` returns no ops for a link that is gone (cannot happen from `remove_links_ops`).
- Link attributes are written in the order system, part-kind, part, part-of, target, tree, then base values; the model sorts them by key anyway.
- `removing_a_derived_node_keeps_its_link` also checks all 19 links remain.
- system_templates.rs was not changed.

NEXT: reviewer
