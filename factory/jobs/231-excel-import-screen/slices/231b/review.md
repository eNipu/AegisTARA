VERDICT: PASS
## For the owner
What changed: the workbench has a new "Excel import" tab. It shows the workbook's sheets, which column each TARA field reads from (click a field to pick another column or "Not mapped"), and a live preview of what the import would add, plus the rows it would skip.
The preview updates when you change the sheet, change a column, or edit the project. The tab closes from its Close button, from close-tab, and when you switch to another project. A file that is not a workbook leaves a message in the status bar and opens no tab.
There are 12 new messages in English, Japanese and pseudo. Nothing is imported yet: the Apply button and the menu command are the next slice (231c).
Look at:
- crates/aegis-workbench/src/app/excel_import.rs:413 — every project change re-runs the import dry run while the tab is open (`changed_skipping` at workbench.rs:1094). That is fine for normal workbooks, but on a very large sheet each edit could feel slow.
- crates/aegis-workbench/src/app/excel_import.rs:152-159 — the Close button waits until the click has finished before it closes the tab (`window.defer`), so the tab never removes itself while it is still handling the click. The extra test `the_close_button_closes_the_drawn_tab` clicks the real drawn button with the column picker open.
- crates/aegis-workbench/src/app/excel_import.rs:383-386 — the status-bar note includes the reader's error text. It comes from the 231a reader, not from cell contents.
Risk: low. Edits the user makes in the tab only call 231a's `ImportScreen` methods, and nothing is written to the project. The preview shows at most 100 skipped rows (`MAX_UNMAPPED_SHOWN`). The live-refresh test would fail without the `refresh_excel_import` call: the stored preview would still show `a`, not `a - 1`. The close-tab and project-switch tests would fail without the `close_tab` branch or the `replace_workspace` call, because the tab would still be open.
View: git -C factory/worktrees/231-excel-import-screen diff 08cacc6b252231aea5188173285f1fa6b49a4f8b..HEAD
## Findings
- none blocking. Two small notes: the "preview failed" line uses the normal text colour rather than an error colour, and the close button sits in a wrapper `div` with a `debug_selector` that exists only for the extra test. Neither is a defect.
## Lesson
none
NEXT: human
