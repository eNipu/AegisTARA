# 087d build

Commit: not made by the builder. This session ran in Taktfab's file-edit harness, which blocks shell commands (`cargo`, `git` and `wc` all needed approval and were refused). Taktfab runs `cargo fmt --all`, makes the unsigned commit with the message "Prepare reusable company library selections and explain ranked matches (087d)", and runs `factory/verify.py`.

Files:
- crates/aegis-client/src/lib.rs: adds `pub mod company_library`.
- crates/aegis-client/src/company_library.rs (new):
  - `selection_facets` and `draft_item`.
  - `CompanySuggestion` and `rank_suggestions`.
  - `decode_company_pack` and `filled_company_pack`.
- crates/aegis-client/src/connection.rs: adds `list_company_library`, `get_company_library_item`, `create_company_library_draft` and `set_company_library_state`. The two writes go through `write_request`, like the other writes.
- crates/aegis-client/src/library.rs: `origin_note` adds ` Sources: <text>` for company packs (`id == company-library`) whose sources are not empty. Line breaks and runs of whitespace become single spaces. The text before it and the built-in pack behaviour stay the same.
- crates/aegis-client/tests/company_library.rs (new).

Done when:
1. `cargo test --locked -p aegis-client --test company_library`: not run, because the harness blocks the shell. The gate runs it.
2. `cargo test --locked -p aegis-client --test library_insert`: not run, for the same reason. The gate runs it. The built-in pack's origin note is unchanged because the new clause only applies to `company-library` packs.
- `cargo fmt --all` and `scripts/ci.sh crates/aegis-client`: not run. Taktfab and the gate run them.

Notes:
- The code was checked by reading it against the model APIs (`AttackTree::parents/children/idx_of`, `Project::step_shared/step_fragment/step_via/step_attack_type/attack_tree_role/asset`, `company::slot_keys/bind_slots/make_pack`). Nothing was compiled. If the gate finds compile or clippy problems, they are mine to fix in rework.
- How the draft is built:
  - One recursive walk, at most 33 frames deep. It counts nodes and checks depth before visiting each node, so it stops at the 257th node or the 33rd level.
  - Strict mode (`draft_item`) refuses a node that has a second parent, uses a shared step or references a fragment.
  - `selection_facets` uses the same walk without refusing those links, so a tree with a shared step still gets suggestions. Past the caps it keeps the facets of the nodes visited before the cap.
- Kind: the draft is tried as Template with `company::slot_keys`. If that fails, it falls back to the base kind: Leaf for a step, Fragment for a non-root gate or the root of a fragment-role tree, otherwise Tree. That kind is validated again, so malformed slot tokens give `EditError::Library`.
- Fields:
  - The draft keeps labels, gates and attack-type keys.
  - It leaves out ratings, needs and keys, notes, aliases, tags and model IDs.
  - The item ID is `"draft"`; the server assigns the UUID.
- Facets:
  - Interface: the kind key of each step linked to an interface.
  - Attack: the step's attack-type key.
  - Asset: the normalized name of each asset whose threat links to this tree.
  - Values are trimmed, lower-cased and cut to 64 chars. Duplicates are dropped and each facet keeps its first 8 values in the order found, which is display order for the branch.
- Ranking:
  - Only Approved rows. Facet name and value are normalized, and unknown facet names are ignored.
  - Each distinct pair that exactly matches the context counts as one hit. Rows with no hits are dropped.
  - Order: most hits first, then normalized name, then item UUID. At most 10.
  - Matches are returned in Facet-enum order, then value. Nothing is sent to the server.
- Server pack (`decode_company_pack`):
  - Refused before decoding if over 64 KiB.
  - Must have pack ID `company-library`, version `1`, exactly one item, and that item's ID must be the one requested.
  - Must equal `company::make_pack(item_id, item, sources)`. That rebuild runs the company authoring checks and the size cap, and catches a changed title or license.
- Filling (`filled_company_pack`): only `bind_slots` validates, and it checks the stored source. The pack is then rebuilt with `LibraryPack::new` and the same metadata, and the 64 KiB cap is checked again. Item ID, attribution (sources) and kind are unchanged.
- The tests count against no line cap, because `verify.py` skips `*/tests/*`. Production lines are about 330.

NEXT: reviewer

## Rework (1.2)

Fixed, but not run: I can't run cargo here, so `cargo test --locked -p aegis-client --test company_library` is unverified. Taktfab will format and commit.

The failure was in the test helper, not the library code. `Op::AddAttackTree` accepts at most 32 nodes, so the 255-node, 256-node and 33-level fixtures were rejected. The `tree` helper in [company_library.rs](file:///Users/lamda/Documents/GitHub/AegisTARA/factory/worktrees/087-company-library/crates/aegis-client/tests/company_library.rs) now seeds the first 32 rows and adds the rest one at a time with `Op::AddTreeNode`.

I did not write `build.md` for this rework round.

087d (commit sha not available yet) NEXT: reviewer
[13 tool calls]
