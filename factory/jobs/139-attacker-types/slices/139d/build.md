Commit: 32312d6b6f1b5fadbfe900f59c440e8030aff742 Let the client edit, show and report attacker types (139d)

Files:
- crates/aegis-client/src/commands.rs
- crates/aegis-client/src/tree_diff.rs
- crates/aegis-client/src/fragments.rs
- crates/aegis-client/src/undo_label.rs
- crates/aegis-client/src/exclusion.rs
- crates/aegis-client/src/view.rs
- crates/aegis-client/src/inspector.rs
- crates/aegis-client/src/attacker_profile.rs
- crates/aegis-client/src/report/doc.rs
- crates/aegis-client/locales/{en,ja,pseudo}/main.ftl
- crates/aegis-client/tests/attacker_types.rs (new, 8 tests covering items a-h)
- crates/aegis-client/tests/undo_every_op.rs
- crates/aegis-client/tests/attacker_profile.rs

Done when:
1. `cargo test --locked -p aegis-client --test attacker_types`: ok, 8 passed
2. `cargo test --locked -p aegis-client --test undo_every_op --test undo_labels`: ok
3. `cargo test --locked -p aegis-client --test attacker_profile --test shared_steps --test shared_fragments --test inspector_view --test excluded_reasons --test report_configuration`: ok
4. `scripts/ci.sh`: ok (fmt, clippy, test; all steps passed in 9 crates)

Notes:
- `view::inspector` has no language: it takes `(ws, ui)` and `UiState` holds no language. So
  `Inspector::attacker_types` uses `m.attacker_type_label(t)`, the same as `attack_types` does,
  and not `attacker_type_label_for_lang`. The Japanese label in test (b) is checked through
  `inspector::inspector_view`, which takes a `Catalog`, on its "攻撃者タイプ" row showing "内部関係者".
- `unchanged` has no arm for `Edit::SetStepAttackType`, only for the shared one. I added only
  `SetSharedStepAttackerType` to match.
- In `report/doc.rs` I added a small helper `attacker_type_text` (localized label, falling back
  to the key) that both the table and the cover summary use. Nothing else in the file changed.
- `tests/attacker_profile.rs`: the active-profile report test expected `factor_count + 1` rows
  in the DOCX table and the XLSX sheet. It now expects `+ 2` and checks that the new
  attacker-type row reads all allowed / none. Its "other factor" lookup also skips the new row.
  No other assertion was loosened. No test outside `crates/aegis-client/tests` failed.
- `undo_every_op`: the shared-step walk now sets and clears `SetStepAttackerType` on the shared
  target and on the tree step, before that step is linked.
- Pseudo strings: `⟦Âttâckér týpé␣⟧`, `⟦Âttâckér týpés␣⟧`, `⟦Éxclûdéd âttâckér týpés␣⟧`.
- Changed source lines (without tests and locales): about 233 added. The prompt gives no cap.

NEXT: reviewer
