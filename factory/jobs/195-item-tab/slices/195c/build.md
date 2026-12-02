# Build 195c

Commit: 2926f7a Add a reusable Markdown editor component to the workbench (195c)

Files:
- crates/aegis-workbench/src/app/markdown_editor.rs (new)
- crates/aegis-workbench/src/app/mod.rs
- crates/aegis-workbench/tests/markdown_editor_view.rs (new)
- crates/aegis-client/locales/{en,ja,pseudo}/main.ftl

Done when:
1. `cargo test --locked -p aegis-workbench --test markdown_editor_view`: 7 passed, 0 failed.
2. `scripts/ci.sh crates/aegis-client crates/aegis-workbench`: all steps passed (fmt, clippy, test in both crates).
3. Owner check: after slice 195d (needs a screen).

Size (L12): 472 counted source lines without the test file (425 + 2 + 45 locale), cap 600.

Notes:
- Platform Enter: gpui-base binds `cmd-enter` (macOS) / `ctrl-enter` to the text box's
  `Enter { secondary: true }` action. GPUI runs key bindings before any key-down listener, so a
  `capture_key_down` alone never saw it (the text box inserted a newline and stopped the
  event; the first test run failed on this). The editor root therefore also has
  `capture_action(on_enter)`, which commits on `Enter { secondary: true }` and stops
  propagation before the text box gets it, so no newline is added. `capture_key_down` still
  handles `escape` (the text box's Escape propagates) and Enter with platform/control when no
  binding exists. The keys test checks the committed text is exactly `"xyz"`.
- `begin_edit` puts the caret at the end of the text (`set_value` leaves it at 0, so typing
  after a click would have gone in front). Not in the prompt; small UX fix, tested by
  `keys_commit`.
- `cancel` / leaving editing also turns `source` off, so a non-editing editor is never in
  source mode. `set_source(true)` does nothing while read-only.
- `md-source` and `md-removed` are added to the locales as asked, but the render has no
  Markdown switch button: the prompt's render list does not include one (presumably 195d).
- `Tool::Mention` uses `insert("@")` at the caret; in `apply_tool` the `Format` match folds
  `Mention` into the `Table` arm only to stay exhaustive (it returned earlier).

NEXT: reviewer
