## Title

230-figures-screen: Figures in GPUI: add, caption, re-attach and delete the report figures of a server project, as the Slint app did (D44)

## Design Reference

- `docs/decisions.md` D44: "figures (230)" is listed as missing from the GPUI app until this job lands; standalone folders' old figures stay in the old files and are not shown (227). ADR `docs/adr/0077-gpui-replaces-slint.md`.
- `docs/requirements.md` ARC-01 (attach PNG, JPEG and sanitized SVG figures with captions to the project or an element; size capped; stored on the server), RPT-06 (figures are report sections), gap G29.
- `docs/engineering-standards.md` section 11 (UI-12): a change Undo cannot bring back may ask first, with the thing named in the title and a main button that says the action; the OS owns the file picker.
- Server side, already on `master`, unchanged: `crates/aegis-server/src/store/blob.rs` (5 MiB per figure, 64 per project, 50 MiB per project, caption up to 512 chars, PNG/JPEG/SVG validation and SVG sanitizing, `validate_target` accepts `""`/`project`, `item_description`, `item_scope` and `<kind>:<uuidv7>` for component, interface, data_flow, trust_boundary, asset, damage, threat, tree, control, goal, claim).
- Client side, already on `master`, unchanged: `crates/aegis-client/src/commands.rs` lines 4880-4904 (`Command::LoadFigures`, `PutFigure { caption, target, data }`, `UpdateFigure { figure_id, caption, target }`, `DeleteFigure { figure_id }`), handled in `crates/aegis-client/src/session.rs` lines 2628-2688 (each needs the edit lease, else an Info notice) with results at 971-1029 (`ProjectView::figures` is updated in place); figures load when a project opens (session.rs 1735). `ProjectView::figures: Vec<report::FigureAttachment>` (`state.rs` 523-525; struct in `report/profile.rs` 116-141). Server exports already put `open.figures` into the report (session.rs 1524-1525). The report places a figure's picture under the project and under components, interfaces, data flows, trust boundaries, assets, threat scenarios and attack trees (`report/doc.rs` `push_target_figures`, 545-564, called at 925, 1053, 1079, 1105, 1129, 1238, 1366, 1458); every figure is listed in the Figures table (885-924).
- Target strings: `crates/aegis-client/src/view.rs` 999-1047 (`element_ref_to_target`, `target_to_element_ref`).
- What the Slint app did (branch `slint-shell`, `crates/aegis-shell/ui/app.slint` 3279-3305, `src/controller.rs` 2469-2504 and 4315-4326): a path field, a caption field, "Add figure" (always on the project), "Delete" without a question, a table of caption, target and format; an update-caption callback existed but no control used it.
- GPUI homes: tabs like `crates/aegis-workbench/src/app/excel_import.rs` (job 231), server projects in `crates/aegis-workbench/src/app/hosted.rs` (`pump_hosted` runs every 50 ms from `shell.rs` 204-239), the command table `crates/aegis-client/src/command_table.rs`, the delete question pattern `crates/aegis-workbench/src/app/server.rs` 239-270.

## Problem & Goal

Since D44 the GPUI app cannot attach a picture to a project. ISO/SAE 21434 work products show the item's architecture and data-flow diagrams; without figures a consultant's TARA report from the new app has none, and the old Slint app is no longer shipped.

After this job, in a server project:
- **See**: the command "Figures" (palette) opens a Figures tab listing every figure of the project: caption, what it is attached to ("Project", "Asset A00", "Removed element"), format (PNG, JPEG, SVG), size in pixels and in bytes. Opening it asks the server for the current list, so another user's figures show too.
- **Add**: "Add figure…" opens the OS file picker; a PNG, JPEG or SVG of at most 5 MB is uploaded with the file name (without extension) as its caption, attached to the target chosen in the tab. A file that is empty, too large or not a picture leaves a note in the status bar and sends nothing.
- **Caption and re-attach**: selecting a row puts its caption in a text field and its target in the "Attached to" chips: "Project", the row's current target, and the element selected in the explorer when the report can place a picture under that kind of element. "Save" sends the new caption and target.
- **Delete**: "Delete…" asks "Delete figure "<caption>"?" (it cannot be undone: the server deletes the file) and deletes on "Delete figure".
- Read-only (not editing): the list shows, the reason is shown in the tab, and Add, Save and Delete are disabled and refused with the read-only reason.
- In a local project, "Figures" leaves the note "Figures can be attached to server projects only." and opens no tab.

Business value (P7): the report the customer receives carries the architecture pictures again, which every ISO/SAE 21434 item definition needs, so consultants can deliver from the GPUI app. Each moving part earns its place: the row, label and file rules live in the toolkit-free `aegis_client::figures` module so they are tested without a window; the client-side file check (size, picture type) gives a clear reason before a 5 MB upload fails on the server; the target chips are limited to kinds the report places pictures under, so a user never attaches a picture that silently does not print; the delete question exists only because the server cannot undo a delete.

## Acceptance Criteria

1. `aegis_client::figures::check_figure` accepts the PNG, JPEG and SVG fixtures (including an SVG whose root follows a 2000-byte comment) exactly when `aegis_server::store::validate_and_sanitize_figure` accepts them (computed by the server's own function in the test), returns `image/png`, `image/jpeg`, `image/svg+xml`; refuses empty bytes (`Empty`), more than 5 MiB (`TooLarge`) and plain text (`NotAnImage`); `MAX_FIGURE_FILE_BYTES == aegis_server::store::MAX_FIGURE_BYTES`. `read_figure` reads a small file and refuses a file over the cap and a missing path. Check: `cargo test --locked -p aegis-client --test figures`.
2. `figure_target` maps the component, interface, data flow, trust boundary, asset, threat, tree and tree-node selections to an `ElementRef` whose wire string `aegis_server::store::validate_target` accepts, and every other selection to `None`. Check: `figures` test.
3. `target_label` gives "Project" for `""` and `"project"`, the Fluent `item-description` text for `item_description`, "Asset A00" for the project's first asset, "Removed element" for an asset id the project lacks, and the raw text for an unreadable target; `figure_rows` normalizes `""` to `"project"` and formats format, dimensions (`640 × 480`) and size (`999 B`, `2 KB`, `5.0 MB`). Check: `figures` test.
4. Every Fluent id of the `# Figures (job 230)` block has text in `en`, `ja` and `pseudo`. Check: `figures` test.
5. In a server project, `show_figures` opens the Figures tab; a figure uploaded through the session appears as a row with its caption, "Project", "PNG" and `640 × 480`; selecting it puts its caption in the field; selecting an asset in the workbench offers it as "Asset A00"; after choosing that asset as the target, selecting a damage scenario offers no element and the chosen target falls back to the selected row's target (`"project"`); `close-tab` closes the tab. In a local project `show_figures` leaves the note and opens no tab. Check: `cargo test --locked -p aegis-workbench --test figures_view`.
6. Read-only, `add_figure` sends nothing and the note is the read-only reason. Editing: `add_figure("System diagram.png", png)` adds a row captioned "System diagram"; a text file leaves "notes.txt is not a PNG, JPEG or SVG picture." and adds nothing; changing the caption and choosing the asset then `save_figure` shows the new caption and "Asset A00"; after leaving and reopening the project the row is still there; `ask_delete_figure` asks, "Cancel" keeps the row through 50 pumps of 10 ms (twice the 250 ms `hosted_command` wait), "Delete figure" removes it. Check: `figures_view`.
7. The command table has 48 commands; `show-figures` has a label, tooltip, icon and handler in every language and is in the palette. Check: `cargo test --locked -p aegis-client --test command_table` and `cargo test --locked -p aegis-workbench --test command_wiring`.
8. `scripts/ci.sh` passes for the whole workspace after the last slice.

Owner check (needs a real window, L11): in a server project press Edit, run "Figures", Add figure… with a PNG from the OS picker, change its caption, attach it to a selected asset, Save, export the PDF report and see the picture under the asset, then Delete… and confirm.

## Decisions

- Figures only for server projects: the figure store is the server's; local folders have none (D44 keeps old folder figures out). Local: a note, no tab.
- Targets offered: "Project" and the selected element when it is a component, interface, data flow, trust boundary, asset, threat scenario or attack tree (a tree node counts as its tree), the kinds whose pictures the report places. A figure already attached elsewhere (damage, goal, item description, a removed element, from the Slint app) keeps that target until the user picks another; its chip is shown.
- An element removed after a figure was attached keeps the figure on the server; the tab shows "Removed element" and the report lists it in the Figures table only. Undo of the removal brings back the same id, so the picture is placed again. No model, snapshot, op log or workspace file changes (L30: nothing is stored in the project).
- The caption of a new figure is the file name without its extension; the user edits it afterwards. Empty captions are allowed (the server allows them); the tab shows "(no caption)".
- Delete asks (section 11 rule 1: the server cannot undo it); Add and Save do not ask.
- The client checks size and picture type only; the server stays the one full validator (dimensions, SVG sanitizing, caption rules). Its refusal arrives through the session's existing error notice in the status bar.
- Feedback: the list updates when the server answers (`pump_hosted` compares the rows every 50 ms while the tab is open); no progress note.
- Opening the tab sends `LoadFigures`, so figures another user added since the project opened show up.
- No picture preview in the tab: the Slint app had none, and rendering untrusted SVG in the window is a separate decision.
- The tab state stays in the workbench view (rows, selection, caption field, chosen target); the rules (rows, labels, targets, file checks) live in `aegis_client::figures`.
- `show-figures` uses the `file` icon (gpui-component 0.9.1 has no image icon) and is listed in the palette, not in a menu, like `show-reports`.
- Size text: under 1024 bytes "N B", under 1 MiB rounded KB, else MB with one decimal, computed in integers.
- The chosen target is always one a chip shows: when the explorer selection or the list changes so that no chip offers it any more, it falls back to the selected row's target, else "Project". Reason: Add or Save must never send a target the user cannot see (EGM readiness finding 3).
- SVG sniffing: the whole file must be valid UTF-8 (`std::str::from_utf8`) and contain `"<svg"`, instead of a 1024-byte window; the server also requires UTF-8 and accepts comments before the root, so a long leading comment is no longer refused on the client (EGM codebase finding 3). At most 5 MiB, once per upload.
- Tab rows and comparisons use only `FigureRow.target` (normalized, `""` becomes `"project"`), never the raw `FigureAttachment.target`, because the server stores the project target as `""` (EGM codebase finding 2).
- EGM review fixes to the plan (2026-12-02): 230a `max_lines` 400 to 460 and 230b 510 to 600 (estimates 310-350 and 400-440 plus the target fallback); 230b adds `mod figures_tab;` before `mod files;` (alphabetical, as `cargo fmt` orders it); 230a names `Catalog::load(Language::En)` and `project.methodology().element_names()` for the test; 230c's Cancel check pumps a fixed 50 times; `crates/aegis-client/tests/palette.rs` and `crates/aegis-workbench/tests/palette_view.rs` count no commands (checked: only fixed queries "cl", "Remote", "e", "zzqx" and the first three entries, none matching "Figures"), so they stay out of `allow`; 230c keeps `"ci": []` because the last slice of a job runs the whole workspace by rule.

## Out of scope

- Figures in local folders, the standalone app, or the conversion of old folders (227).
- Replacing a figure's picture in place, picture previews, drag and drop, several files at once.
- Changes to the server, the proto, the session's figure commands, the report builder, the snapshot or the op log.
- Showing figures in the Reports tab preview.
- Updating D44 and the requirement table (documentation after the code).
