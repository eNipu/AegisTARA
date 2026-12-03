# Build 236-base-inheritance-rest / 236c

236c pending NEXT: planner


```
crates/aegis-client/locales/en/main.ftl            |   1 +
 crates/aegis-client/locales/ja/main.ftl            |   1 +
 crates/aegis-client/locales/pseudo/main.ftl        |   1 +
 crates/aegis-client/src/base.rs                    | 368 ++++++++++++++++++---
 crates/aegis-client/src/commands.rs                |  20 ++
 crates/aegis-client/tests/base_structure.rs        | 320 ++++++++++++++++++
 crates/aegis-workbench/src/app/inspector.rs        | 146 ++++++--
 .../aegis-workbench/tests/base_inheritance_view.rs |  69 +++-
 8 files changed, 849 insertions(+), 77 deletions(-)
```

## Rework 1

Commit: 7dbc6d7cc80541ed90dd147b8dc577391d25e774 Compare missing-part lists with slice references (236c)
Files: crates/aegis-client/tests/base_structure.rs

Gate failure fixed: clippy `cloned_ref_to_slice_refs` (3 sites, lines 87/148/279) —
replaced `assert_eq!(missing, [old.clone()])` with `assert_eq!(missing, std::slice::from_ref(&old))`.
No behavioral change.

Done when:
- `cargo fmt --all` — pass
- `scripts/ci.sh crates/aegis-client crates/aegis-workbench` — all steps passed in 2 crate(s)
- `cargo test --locked -p aegis-client --test base_structure` — 6 passed
- `cargo test --locked -p aegis-workbench --test base_inheritance_view` — 2 passed

Notes: test-only fix; no library code touched.

NEXT: reviewer

## Rework (1.2)

236c 7dbc6d7cc80541ed90dd147b8dc577391d25e774 NEXT: reviewer

