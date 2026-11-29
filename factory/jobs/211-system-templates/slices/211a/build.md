Commit: f360268208a8af77c0069e50c3d81e8aa2740c45 Hold system templates with integration properties in library packs (211a)

Files:
- crates/aegis-model/src/library.rs
- crates/aegis-model/packs/library-demo.json
- crates/aegis-model/tests/library.rs
- crates/aegis-model/tests/library_templates.rs (new)
- crates/aegis-client/src/library.rs
- crates/aegis-client/tests/library_view.rs
- crates/aegis-client/tests/library_insert.rs

Done when:
1. `cargo test --locked -p aegis-model --test library` -> ok, 16 passed, 1 ignored (the rehash authoring test)
2. `cargo test --locked -p aegis-model --test library_templates` -> ok, 21 passed
3. `cargo test --locked -p aegis-client --test library_view --test library_insert` -> ok, 7 + 13 passed
Also: `cargo fmt --all` clean; `scripts/ci.sh crates/aegis-model crates/aegis-client` -> all steps passed (fmt, clippy, test for both crates).

Notes:
- The hash of `pack(vec![item("x", "X")])` was printed on the unchanged code
  (`c13d20b3...ae1f67`) and the new test `a_pack_without_templates_keeps_its_hash` pins it.
  The temporary print test was removed before the change.
- Messages the prompt did not name, which I chose: `Limit("too many template properties or values")`,
  `Limit("too many template components or interfaces")`, `Limit("too many template assets or threats")`,
  `Limit("a template has too many switches")`, `Limit("a node needs too many properties")`,
  `Limit("an interface needs too many properties")`, `Invalid("a needs key is empty")`,
  `Invalid("a template part has no name")`, `Limit("a template name is too long")`,
  `Invalid("a template methodology key is empty")`, `Limit("a template methodology key is too long")`.
- I added a private cap `MAX_ASSET_PROPERTIES = 32` for an asset's `properties` list. The prompt names no cap
  for it, and an untrusted list should not be unbounded. It shares the "too many template assets or threats" Limit.
- Interface `needs` entries get no separate text check: each one must be one of the template's switch keys,
  and those keys are already checked.
- Template key length (more than 24 chars) is refused with the same `Invalid("a template key is not a lower-case
  key")` as a bad pattern, as the prompt says.
- `library_insert.rs`: the existing test `every_item_of_the_demo_pack_inserts_as_a_tree_and_links_to_a_threat`
  iterates every demo item, so it now skips `System` items. Inserting one is refused by design, and the new test
  `a_system_template_is_not_inserted_as_a_tree` covers that case. The test file is in the allowed list.
- The demo JSON was edited with a script (pack_version 1.1.0, two items appended at the end) and then
  canonicalised by `rehash_the_demo_pack`.
- Changed source lines (no tests, no JSON): 451 (438 + 13), cap 560.

NEXT: reviewer
