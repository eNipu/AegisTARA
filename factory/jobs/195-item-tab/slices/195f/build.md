# Build 195f

Commit: 169b763 Edit components, flows and trust boundaries on the item schematic (195f)

Files:
- crates/aegis-workbench/src/app/item_edit.rs (new: `add_component`, `begin_connect`/`connecting`/`cancel_connect`/`connect_to`, `add_boundary`, `boundary_rows`, `set_member`, `flow_rows`, `remove_flow`, `remove_picked`, toolbar `schematic_tools`, side panel `edit_panel`)
- crates/aegis-workbench/src/app/item_tab.rs (fields `connecting`, `refocus`; on_key F2/Delete/Backspace/Enter-while-connecting/Escape; toolbar shown also with no components; hit layer connects while connecting; rename input in place of the box label; flows and boundaries lists in the panel; Escape capture on the panel cancels the rename)
- crates/aegis-workbench/src/app/item_text_page.rs (`begin_rename`/`commit_rename` handle `ElementRef::Component` → `Edit::RenameComponent`; `cancel_rename` sets `refocus`; `run_entry_edit` is `pub(super)`)
- crates/aegis-workbench/src/app/mod.rs (`mod item_edit;`)
- crates/aegis-client/locales/{en,ja,pseudo}/main.ftl (11 keys each)
- crates/aegis-workbench/tests/item_schematic_view.rs (new, 5 tests)

Done when:
1. `cargo test --locked -p aegis-workbench --test item_schematic_view`: 5 passed.
2. `cargo test --locked -p aegis-workbench --test item_schematic_view --test item_lists_view --test item_text_view --test v3_workbench_ui --test system_templates_view --test base_review_view`: all ok (3, 4, 5, 6, 3, 30 passed).
3. `scripts/ci.sh`: exit 0 (fmt, clippy, test ok; all steps passed in 8 crates).
4. Owner check on screen: not done by the agent (L11).

Notes:
- Source size: 477 changed source lines without the test file (cap 580).
- `set_entries` used to close any rename whose target was not a listed entry; that would have closed a component rename on every reload. It now keeps the rename while the component box is drawn (`rename_shown`).
- `begin_rename` takes the component name from the model (`project.component(idx).name()`), not the box label, because the box label starts with the visual ID.
- Refocus: `cancel_rename` (called by `commit_rename` too) sets `refocus`; `render` calls `window.focus(&self.focus_handle, cx)`. The keys test checks that the tab has focus after Enter and that Delete then reaches `on_key`.
- `on_key` returns early while the rename input has focus. Escape in that input is caught by a `capture_key_down` on the side panel, as the Text page already does.
- If `connect_to` gets the source box itself, it refuses and connecting goes on, so the user can still click the right box. Clicking Connect again while connecting cancels it.
- The ja strings use 信頼境界 for "trust boundary", which matches the existing ja keys (`inspector-rev-boundary-members`).
- The flow remove buttons reuse the existing `item-entry-remove` ("Remove") label, so no extra key was added.

NEXT: reviewer
