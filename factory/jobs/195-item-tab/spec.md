## Title

195 Item tab: the item definition editor per system. One Markdown editor for its texts (formatted view, toolbar, `@` mentions, source toggle), the functions and assumptions, and editing on the schematic, where every box is a component.

## Design Reference

- Backlog line: `factory/backlog.md` line 47 ("Item definition per system ... (195-item-tab, with 193 and 194)").
- `docs/design/project-explorer.md` section 6.1 (one Markdown editor for every text: live mode, toolbar, `@` mention chips that follow renames, source mode, owner Q3) and 6.2 (the schematic: every box is a component and every line an interface or flow; drawing one creates the element and deleting it removes it in one undo step; colours come from the system colour; free figures come later, owner Q4), section 10 items Q3 and Q4.
- `docs/design/workbench-gui-first.md` section 3 rows "Item definition, text" and "Item definition, structure", section 7 row 195 ("becomes the item editor: sections with light text, pictures, and editing on the diagram canvas. Size L").
- `docs/design/workbench-breakdown.md` rows 193, 194 and 195.
- `docs/decisions.md` D38 (Markdown item definition; the diagram is drawn from the model), D40 (GUI first; files are storage only; updated by owner Q3 to allow Markdown editing), D43 (every change goes through the business logic), D44 (GPUI only).
- Code, checked on 2026-12-01:
  - `crates/aegis-workbench/src/app/item_tab.rs` (633 lines): the schematic is **read-only** (pick a box, list its threats, open one) and draws **every** component of the project on every Item definition tab, whichever system it belongs to. It has the integration and Base changed strips (jobs 211, 212).
  - `crates/aegis-client/src/item_diagram.rs`: `item_diagram(project)` lays out all components, boundaries and flows with `aegis_canvas::data_flow_diagram` (automatic layout, no stored positions).
  - There is **no Markdown editor** and no Markdown code in the workspace. `gpui-component` 0.9.1 (already a dependency) has `TextView::markdown` (formatted view, `on_link_click`), `Textarea`/`TextareaState` (multi-line input with `insert`, `replace`, `set_selected_range`, `selected_range`, `cursor`, `set_value`, `value`, `InputEvent::{Change, Blur, Focus}`).
  - Texts in the model: `ElementRef::ItemDescription` and `ElementRef::ItemScope` (project level, up to 15,000 chars) and `ElementRef::Element(system)` (the system's description, up to 8,000 chars), all set by `Edit::SetDescription`. Removals already clear descriptions in the same undo step (`clear_descriptions_before_removal`, `crates/aegis-client/src/commands.rs` line 1736).
  - Functions are generic elements (`ElementKind::Function`, prefix `F`, may link components) but **no `Edit` creates, renames or removes one**; only the Excel import makes them. Assumptions have `Edit::AddAssumption`, `RenameAssumption`, `RemoveAssumption`, but no GPUI screen edits them.
  - Component, interface, data flow and trust boundary edits exist (`Edit::AddComponent` ... `RemoveTrustBoundary`, `commands.rs` lines 312-482). A `Batch` cannot add a component and then move it into a system, or add a boundary and then put members in it (each edit is built against the project before the batch).

## Problem & Goal

The item definition is the first work product of an ISO/SAE 21434 TARA (clause 15.3): what the item is, its scope, its functions, its assumptions and its architecture. Today a consultant using the GPUI app can look at a drawing of all components of the project but cannot write a single word of the item description, cannot add a function or an assumption, and cannot change the architecture on the drawing. They must switch to grids or Excel and the assessor sees a report section with an empty item description.

After this job each system's Item definition tab has two pages:

- **Text**: Description (the system's own text; the project's item description on the project and "Not in a system" tabs) and Scope (one text for the whole project, marked as such), then the Functions of that system and the project's Assumptions, each with its own description. Every text uses one Markdown editor: formatted by default, click to edit, a toolbar (bold, italic, heading, list, numbered list, link, table, `@`), `@` mentions that insert a link to an element and always show its current ID and name, and a "Show Markdown" switch.
- **Schematic**: only the components of that system (all of them on the project tab), and the user can add a component, connect two boxes with a data flow, draw a trust boundary around a box, add or remove boxes from boundaries, rename and delete, each one undo step.

Business value: the consultant writes the whole item definition in the tool, in the order the standard asks, with links to the components that stay right after renames, so the report's item definition is complete and the assessor can follow every mention. Editing the architecture where it is drawn removes the round trip through grids that makes new users give up.

## Acceptance Criteria

1. `aegis_client::item_text` turns an element into a mention link `[<visual id> <name>](aegis:<kind>/<uuid>)` and back, for all 15 kinds (component, interface, data-flow, trust-boundary, asset, damage, threat, tree, shared-step, control, goal, claim, party, condition, assumption). `display_markdown` rewrites every mention label to the element's current visual ID and name and marks a removed one; `mentions_as_text` replaces each mention by its label as plain text. Neither panics on any UTF-8 input (property test). Check: `cargo test --locked -p aegis-client --test item_text`.
2. `item_text::format_change` gives the text change for bold, italic, heading, bullet list, numbered list, link and table on any selection; bold, italic, heading and both lists undo themselves when applied twice to the result's selection (property test), and the result's ranges are always on char boundaries. `mention_query` finds the `@query` before the cursor; `mention_candidates` lists elements by visual-ID prefix, then by name. Check: `cargo test --locked -p aegis-client --test item_text`.
3. New edits, each one undo step and undone to an equal project: `Edit::AddSystemComponent` (a component made straight into a system), `Edit::AddTrustBoundaryAround` (a boundary made with members), `Edit::AddFunction` (optionally linked to a component), `Edit::RenameFunction`, `Edit::RemoveFunction` (also removes the function's links and its description; undo brings them back). Check: `cargo test --locked -p aegis-client --test item_edits`.
4. `item_diagram(project, owner)` draws only the components of `Owner::System(s)`, only components in no system for `Owner::Unassigned`, and all for `Owner::Project`; boundaries keep only drawn members, and flows need both ends drawn. `item_text_sections`, `item_functions` and `item_assumptions` list the texts and entries of an owner. A report's description text shows mentions as plain labels. Check: `cargo test --locked -p aegis-client --test item_edits --test item_text` and `cargo test --locked -p aegis-client --test report_builder`.
5. In GPUI, the Markdown editor component shows formatted text, edits on click, applies the toolbar, refuses a text over its length limit with a message, commits on Done, Escape or ⌘/Ctrl+Enter, cancels on request, and opens every text in source with the "Show Markdown" switch. Check: `cargo test --locked -p aegis-workbench --test markdown_editor_view`.
6. In GPUI, the Item definition tab has a Text page with the Description and Scope editors; a commit is one undo step; a mention shows the element's current name after a rename; typing `@` and part of an ID or name lists matching elements and picking one inserts the mention. Check: `cargo test --locked -p aegis-workbench --test item_text_view`.
7. In GPUI, the Functions and Assumptions sections of the Text page add, rename, remove and describe entries with undo; a function added on a system tab is linked to the component picked on the schematic. Check: `cargo test --locked -p aegis-workbench --test item_lists_view`.
8. In GPUI, the Schematic page adds a component into the tab's system, connects the picked box to another box with a data flow, makes a trust boundary around the picked box, switches boundary membership and removes a data flow from the side panel, renames with F2 and removes with Delete; each is one undo step. Check: `cargo test --locked -p aegis-workbench --test item_schematic_view`, and the existing `cargo test --locked -p aegis-workbench --test v3_workbench_ui --test system_templates_view --test base_review_view` still pass.
9. Every new user-facing text exists in `crates/aegis-client/locales/{en,ja,pseudo}/main.ftl` with hyphenated ids. Check: `scripts/ci.sh`.
10. The whole workspace passes. Check: `scripts/ci.sh`.
11. Owner check (needs a screen, lesson L11, not for an agent): in the GPUI sample, open a system's Item definition, write a description with bold and a list, mention a component with `@`, rename that component and see the mention follow, add a function, then add a component and connect it on the schematic, and undo each step.

## Decisions

- **No Markdown structure block in a file (job 193 is dropped from this job).** The components, interfaces, flows and boundaries stay elements in the workspace JSON files (D32); the schematic edits them through `Edit`s. Reason: D40 makes files invisible to users, and a second storage form of the same structure would need syncing in both directions for no business value (P7). Job 194's diagram already exists as `item_diagram`.
- **Empty trust boundaries are kept.** `AddTrustBoundaryAround` with no components makes an empty boundary, and removing the last member keeps the boundary; the schematic side panel lists empty boundaries so a box can be put back. Reason: the model and the existing `Edit::AddTrustBoundary` already allow empty boundaries, and silently deleting one would lose its name and links.
- **One item-tab reader.** The workbench refresh and `ItemTab::reload` share `Workbench::item_view(owner)`, so a tab that skips the refresh after its own edit reads exactly what the others get. Reason: two copies of the refresh would drift.
- **"Live mode" is per text, not per line.** A text shows formatted until clicked; while edited it shows its Markdown in a `Textarea` with the toolbar. Reason: per-line live formatting needs a custom text editor on `gpui-base`'s editor host, which is not exported through `gpui-component`; per-text editing gives the same work flow now. Per-line live mode is a follow-up.
- **Mention format:** a standard Markdown link `[C04 Gateway](aegis:component/<uuid>)`. The ID makes it follow renames; the label is rewritten at display time, so stored text never changes behind the user's back. Any Markdown reader shows it as a normal link. Removing the element leaves the link; the display marks it removed and undo brings it back with the same ID. Reason: no new syntax, no new storage.
- **Link clicks:** an `aegis:` link opens the element; an `http`/`https` link opens in the browser; any other scheme does nothing. Reason: project text may come from another user of a hosted project.
- **Scope and Assumptions are project-wide** and shown on every Item definition tab with a "Whole project" mark; the Description is per system. Reason: the model has one scope and assumptions are project applicability switches (D27); a per-system scope would be a format change with no customer asking for it yet.
- **Functions of a system** are the functions linked to a component of that system; "Not in a system" shows functions linked to no system component; the project tab shows all. On a system tab, Add function needs a picked component (it is linked to it); elsewhere the link is optional. Reason: functions belong to systems only through their components (ARC-06), so this needs no new storage.
- **No stored diagram positions.** The schematic keeps the automatic layout; adding a box or a flow re-lays it out. Reason: positions would be a new stored format.
- **A flow between two systems** shows only on the project tab. Reason: the system tab draws only its own boxes; drawing foreign boxes is a later design question.
- **Text page and Schematic page** are two pages of the one tab with a switch; the Schematic is the default so existing keyboard use and tests keep working.
- **Escape commits** an edited text (it does not discard it); undo is the way back. Reason: losing typed text on Escape is worse than one undo (UI-10).
- **No commit on focus loss.** A text commits on Done, Escape, ⌘/Ctrl+Enter, when the source switch turns off, and when another text of the same tab starts editing. Reason: toolbar clicks can move focus out of the text box, and a commit there would close the editor under the user. Committing open drafts when the app closes is a follow-up.
- **Pasted images are out of this job.** Figure attachments exist only on the server path (job 073); a local attachment store is a storage format of its own.
- **Inspector descriptions stay plain text** in this job; they move to the same editor component in a follow-up.

## Out of scope

- The Markdown structure block (193) and stored diagram positions.
- Per-line live formatting, paste from Word or a web page as clean Markdown, pasted images, free figures (owner Q4).
- Interfaces on the schematic (still edited in the Interfaces grid), external entities, labels, groups, snap, align, minimap changes.
- The inspector's description field, report layout of Markdown (reports get plain mention labels only).
- Linking a function to more components or moving it after creation (grids or a later job).
