# Build 230a

Commit: 2536ae1 Add figure rows, target labels and file checks for the Figures tab (230a)

Files:
- crates/aegis-client/src/figures.rs (new)
- crates/aegis-client/src/lib.rs (`pub mod figures;` between `explorer` and `find`)
- crates/aegis-client/locales/en/main.ftl, ja/main.ftl, pseudo/main.ftl (`cmd-show-figures`, `cmd-show-figures-tip` after `cmd-import-excel-tip`; `# Figures (job 230)` block of 18 ids at the end)
- crates/aegis-client/tests/figures.rs (new)

Done when:
1. `cargo test --locked -p aegis-client --test figures`: 7 passed, 0 failed.
2. `scripts/ci.sh crates/aegis-client`: fmt ok, clippy ok, test ok; all steps passed.
`cargo fmt --all` was run before both.

Notes:
- Counted source lines (without tests): 271 + 1 + 3 x 22 = 338, under the `max_lines` of 460.
- `figure_target` and the private `kind_name` match every variant, with no wildcard arm. `target_label` has a `_` arm only for the "any other ref" case that step 8 describes; the kind names come from `kind_name`, which is exhaustive.
- `check_figure` reads the whole file for SVG (`from_utf8` + `contains("<svg")`), so the 2000-byte leading comment fixture passes. The server's `validate_and_sanitize_figure` accepts it too.
- Tests go a little past the prompt: a file of exactly `MAX_FIGURE_FILE_BYTES` is still accepted (boundary, L09), the row test checks that a JPEG gives `JPEG`, and every mapped selection's wire target is checked with the server's `validate_target`. `TreeNode` is checked on its own and counts toward the 8 mapped ones.
- The ids test takes the lines after the heading up to the next `#` line, checks there are exactly 18 that all start with `figures-`, then adds the two `cmd-show-figures*` ids, and checks En, Ja and Pseudo.
- Pseudo texts were generated with the given letter map (capitals too), with `␣␣` when there is a placeholder, and placeholders left as they are.

NEXT: reviewer
