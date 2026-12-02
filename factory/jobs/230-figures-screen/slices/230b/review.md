VERDICT: PASS
## For the owner
What changed: Server projects get a Figures tab, opened for now through `Workbench::show_figures`. It lists each figure (caption, what it is attached to, format, pixel size, byte size) and refreshes on each 50 ms pump while it is open.
Clicking a row fills the caption field and the "Attached to" chips: Project, the row's own target, and the element selected in the explorer. If a chosen target stops being offered, it falls back to the row's own target or to Project.
A local project only gets the note "Figures can be attached to server projects only." The tab closes with close-tab and when the workspace is replaced. The Add, Save and Delete buttons come in 230c.
Look at: crates/aegis-workbench/src/app/figures_tab.rs:183 (`keep_target_offered`: keeps the chosen attachment target to one a chip shows, which is what 230c will save); crates/aegis-workbench/src/app/hosted.rs:134 (`refresh_figures` runs on every pump: it clones the session view and compares rows, at most 64 figures, and only while the tab is open); crates/aegis-workbench/src/app/workbench.rs:747 (`figures_selected` is called from `select_element_skipping` with `sel` and does not read the inspector again, as required).
Risk: low. The view only reads server data and sends `LoadFigures`, and it shows server text as plain labels. `figures_view` checks the upload follow (it would fail without the pump hook), the caption fill on select, the asset chip, the fallback when the chip goes (it would fail without `keep_target_offered`) and close-tab. The damage-scenario step uses a random id that is not in the project, so it shows that an element not offered clears the chip, not the damage rule itself (that rule belongs to 230a). When the selected row disappears from the server, the caption field keeps its old text. 230c should clear it or disable Save when no row is selected.
View: git -C factory/worktrees/230-figures-screen diff 2536ae17a6412f81ed2ce6773bfe2409981ae02e..HEAD
## Findings
- none
## Lesson
[planner] When a later slice's buttons use a field added now (here `FiguresTab.workbench`), say so in the prompt and tell the builder to use `#[expect(dead_code, reason = ..)]`. The next slice's prompt must then say to delete that attribute.
NEXT: human
