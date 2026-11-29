# Build 211c

Commit: 298684c Make a system from a template in the palette and answer its integration properties (211c)

Files:
- crates/aegis-client/src/palette.rs
- crates/aegis-client/tests/palette.rs
- crates/aegis-client/locales/en/main.ftl
- crates/aegis-client/locales/ja/main.ftl
- crates/aegis-client/locales/pseudo/main.ftl
- crates/aegis-workbench/src/app/workbench.rs
- crates/aegis-workbench/src/app/item_tab.rs
- crates/aegis-workbench/tests/system_templates_view.rs (new)

Done when:
1. `cargo test --locked -p aegis-workbench --test system_templates_view`: ok, 3 passed
2. `cargo test --locked -p aegis-client --test palette`: ok, 8 passed
3. `scripts/ci.sh`: ok (fmt, clippy, test; all steps passed in 9 crates)
4. Owner check (needs a screen, not tried): palette > "New system from template: ECU", open ECU > Item definition, press No on "Physical diagnostic access (OBD)", open the ECU's attack tree and see the diagnostic branch hatched with its reason; undo brings it back.

Notes:
- Size: 244 changed source lines (src only) against max_lines 440. With tests and locales it is 448 added and 13 removed. Lesson L12 counts source without tests.
- `IntegrationStrip` sits in the private `item_tab` module. `app/mod.rs` re-exports only `ItemTab`, and that file is outside the allowed list, so the type cannot be named from outside the crate. The tests reach it through `ItemTab::integration()` and do not need the name. A one-line `pub use` in `mod.rs` would fix this if wanted.
- `integration_strip` takes the template name from `self.library.item_by_id(<id after "/">)`. If that lookup fails it shows the raw attribute text. It does not check the pack id, as the prompt says.
- `toggle_integration` skips its own tab in `changed_skipping` and reads the new strip inside the same `wb.update`. Undo then refreshes it through the `Body::Item` loop, which now also calls `set_integration` for every Item tab keyed `Owner::System(s)`.
- Only the chip that is not highlighted takes a click, so pressing the current answer does nothing.
- Pseudo locale: accents follow the file's own letters (â é î ô û ý), with one `␣` pad.

NEXT: reviewer
