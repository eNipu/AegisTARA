# Build 212a

Commit: e6f2e44 Add the base link kind, pack node keys and the base parts of a template (212a)

Files:
- crates/aegis-model/src/element.rs (ElementKind::BaseLink, BASE_LINK row, KINDS/ALL/def)
- crates/aegis-model/src/library.rs (ItemNode::key; check_tree refuses a bad or repeated key)
- crates/aegis-model/packs/library-demo.json (ecu-base node keys, rehashed with the ignored aid, still one line, pack_version 1.1.0)
- crates/aegis-model/tests/elements.rs (base_link_row)
- crates/aegis-model/tests/library.rs (key: None at the three literals)
- crates/aegis-model/tests/library_templates.rs (key: None; a_bad_node_key_is_refused, a_repeated_node_key_is_refused, a_pack_with_node_keys_round_trips)
- crates/aegis-client/src/base.rs (new), crates/aegis-client/src/lib.rs (pub mod base)
- crates/aegis-client/tests/base_parts.rs (new: ecu_template_parts, parts_without_keys_use_index_paths, tree_item_is_refused, keys_round_trip)

Done when:
1. `cargo test --locked -p aegis-model --test elements --test library --test library_templates`: ok (40, 16 + 1 ignored, 24 passed)
2. `cargo test --locked -p aegis-client --test base_parts`: ok (4 passed)
3. `cargo test --locked -p aegis-client --test system_templates`: ok (9 passed)
Also: `cargo fmt --all` clean; `scripts/ci.sh crates/aegis-model crates/aegis-client`: all steps passed.

Notes:
- Counted source lines: 296 (cap 300). To fit, `base.rs` checks the 256-char cap once over all parts at the end, not once per part, and the PartKind/gate_key doc examples were moved into the `keys_round_trip` test.
- Errors: an item index out of range gives `EditError::Missing`, like `derive_ops`. A template that is not a system template, a missing tree item, or an unknown interface kind, property or category gives `EditError::Library` with the same text as `derive_ops`. Keys are cut to 64 characters (L33). `part` and `part_of` count toward the "a base value is too long" check too.
- Node keys: the key check uses `is_template_key` (at most 24 chars). The repeated-key test also shows that the same key in two different items is allowed. The bad-key test covers both an upper-case key and one of 25 characters.
- If a step names an attack type the methodology does not have, AttackType is left out, not refused (as the prompt asks).
- Node paths: `@`, `@{i}` for children of the root, and `{path}.{i}` below that. Children are visited in order using a stack, with no recursion.

NEXT: reviewer
