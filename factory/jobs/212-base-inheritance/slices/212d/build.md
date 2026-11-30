# 212d build

Commit: 3841abe Show base marks in the explorer and Reset to base in the inspector (212d)
Files:
- crates/aegis-workbench/src/app/workbench.rs (`library()`, `explorer()`, `template_name()`, used by `integration_strip`; `show_rows` sets base marks)
- crates/aegis-workbench/src/app/panels.rs (`base_marks` field, `set_base_marks`, `base_mark`; `row` takes `Option<BaseMark>`, shows `↳` / `↳•` after the link mark in `ink_muted`)
- crates/aegis-workbench/src/app/inspector.rs (`base` field, `base()`, `reset_to_base(row)`, `render_base` section after the fields)
- crates/aegis-client/locales/{en,ja,pseudo}/main.ftl (14 messages each, after `inspector-details`)
- crates/aegis-workbench/tests/base_inheritance_view.rs (new)

Done when:
1. `cargo test --locked -p aegis-workbench --test base_inheritance_view`: 1 passed.
2. `cargo test --locked -p aegis-workbench --test system_templates_view`: 3 passed.
3. Owner check on screen: not run (needs a screen, L11).
Before you commit: `cargo fmt --all` clean; `scripts/ci.sh crates/aegis-workbench`: fmt, clippy, test all ok.

Notes:
- Size: 230 added + 12 removed source/locale lines (tests not counted), cap 260.
- `reset_to_base` follows `switch_off`: applies with `apply_edit_skipping(.., Some(me))`, then rebuilds `view` and `base` itself. The explorer still refreshes through `changed_skipping`.
- The test finds the template's "ECU firmware" by name AND by having a base mark, in case the sample also has an asset with that name. The template is found with `w.library().item_by_id("ecu-template")`. It also checks that no overrides remain after the reset, and that undo brings back the name "Main firmware".
- Pseudo text follows the newest entries' style (vowels and y accented, wrapped in `⟦…␣⟧`).
- Missing values show as `inspector-base-none`. The `{ $count }` of `inspector-base-own` is passed as a string, because `Catalog::tr_with` takes only `&str` args.

NEXT: reviewer
