Commit: 5acb0a2 Add the sample TARA to an empty server project (229b)

Files:
- crates/aegis-client/src/sample.rs (`can_add_sample`)
- crates/aegis-client/src/command_table.rs (row `add-sample`, 46 commands)
- crates/aegis-client/locales/{en,ja,pseudo}/main.ftl (5 ids each)
- crates/aegis-client/tests/command_table.rs (46)
- crates/aegis-client/tests/sample_offer.rs (new)
- crates/aegis-workbench/src/app/{commands,workbench,overview_tab,hosted}.rs
- crates/aegis-workbench/tests/server_sample.rs (new)

Done when:
1. `cargo test --locked -p aegis-client --test sample_offer` - passed (4 tests).
2. `cargo test --locked -p aegis-client --test command_table --test palette` and `-p aegis-workbench --test command_wiring` - passed.
3. `cargo test --locked -p aegis-workbench --test server_sample` - passed (server fill, repeat refusal, reopen keeps counts, read-only and local refused).
4. `cargo test --locked -p aegis-workbench --test hosted_edit` - passed.
5. `scripts/ci.sh` - all steps passed (fmt, clippy, test).

Notes:
- Source lines changed (non-test): about 94 added, 5 removed; tests add about 400 lines.
- `refresh_overview` now also runs from `sync_hosted` when `changed`, so the button follows taking and giving back the edit lock; the test checks it appears after begin-edit and goes away after the fill.
- palette.rs and palette_view.rs needed no change (no command count asserted).
- The `add-sample` row has no key binding and is in the palette.

NEXT: reviewer
