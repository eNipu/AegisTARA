# Build 230b

Commit: 806a4b8 Show a Figures tab that lists the server's figures with a caption field and target chips (230b)

Files:
- crates/aegis-workbench/src/app/figures_tab.rs (new, 394 lines incl. docs)
- crates/aegis-workbench/src/app/mod.rs (+2)
- crates/aegis-workbench/src/app/workbench.rs (+10)
- crates/aegis-workbench/src/app/hosted.rs (+2 -1)
- crates/aegis-workbench/src/app/files.rs (+1)
- crates/aegis-workbench/tests/figures_view.rs (new, 391 lines)

Done when:
1. `cargo test --locked -p aegis-workbench --test figures_view`: ok, 2 passed (figures_follow_the_server covers list, upload follow, select fills caption, asset offered, damage not offered, unoffered target dropped back to the row's "project", close-tab).
2. Same command: a_local_project_gets_a_note passes (note text and no tab).
3. `cargo test --locked -p aegis-workbench --test hosted_edit`: ok, 6 passed; `--test v3_workbench_ui`: ok, 30 passed.
Also: `cargo fmt --all` clean; `scripts/ci.sh crates/aegis-client crates/aegis-workbench`: all steps passed in 2 crates.

Notes:
- `FiguresTab.workbench` is required by the prompt but not read until slice 230c, so rustc warned "field never read". I put `#[expect(dead_code, reason = "the Add, Save and Delete buttons of slice 230c send through it")]` on the field; 230c must delete the attribute when it reads the field, or `expect` itself fails the build.
- The test waits with `until` for the asset to reach the workspace after `apply_edit` and before `select_element`, because a hosted edit may land in the workspace after a later pump. In this run `apply_edit` returned true as specified.
- The test helper `select` calls `select_element` through the workbench, so it goes through `select_element_skipping` -> `figures_selected` (it never reads the inspector).
- `refresh_figures` clones the session view (`link.session.view()`) every 50 ms pump while the tab is open, as the prompt specifies. Nothing runs while the tab is closed.
- From the harness, I dropped `note`, `reopen` and `back_to_start` (unused here). `create` returns nothing.
- Source lines without tests: about 410 (new tab file 394 including docs and render code, plus 15 wiring lines). The prompt gives no max_lines.

NEXT: reviewer
