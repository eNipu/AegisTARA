VERDICT: PASS
## For the owner
What changed: A new module `aegis_client::excel_import` holds the state of the Excel import screen. It covers the chosen file, the sheet and column choices, and a dry-run preview that is recomputed after every change.
It also adds a file reader capped at 16 MiB and 11 new labels in English, Japanese and pseudo. The importer itself is unchanged.
Seven tests cover these, using a sample TARA export that now includes two components so the Components sheet exists.
Look at: crates/aegis-client/src/excel_import.rs:228. `set_column` starts from the mapping the user sees, not the one first requested, so moving one column keeps the others. No test checks this (see Risk).
crates/aegis-client/src/excel_import.rs:158. `read_file` reads at most cap+1 bytes through `take` and gives a fixed error text. This is the size limit at the boundary for untrusted files.
crates/aegis-client/src/excel_import.rs:297. `headers()` matches the sheet by its exact name. This works because `active_sheet()` returns the workbook's own spelling of the name.
Risk: Low. One requirement is proven only by reading the code: "set_column keeps the other shown columns". The components-sheet test would still pass if `set_column` started from the requested mapping instead, because removing the Asset column leaves the mapping empty, and an empty mapping makes the importer detect the columns again. The code at :228 does the right thing (`self.mapping().clone()`). Pinning the sheet is also not tested, as the prompt expected: the importer already sets the sheet in its result. No panics in library code, no new dependency, the error text has a fixed length, and no hash map holds untrusted input (HashSet appears in tests only).
View: git -C factory/worktrees/231-excel-import-screen diff 1bcf5a849ebabeac1ba3bb62c41fb0deb80d8e23..HEAD
## Findings
- None blocking. Each "Done when" item is met as written:
  1. The 16 hand-written mapping literals are checked, plus clearing a column back to the default and the order of `ALL`.
  2. Open, missing sheet, the components sheet with `component_col` moved to the ID column, an out-of-date preview after `refresh`, and the `read_file` cap are each tested with values that would catch a wrong result: `components_to_add == 2`, counted independently from `read_workbook`.
  3. The en, ja and pseudo labels are checked for the `[id]` fallback.
  4. The report_builder round-trip still passes (gate).
- Suggestion for slice 231b (not a defect here): in `a_column_moved_on_the_components_sheet_keeps_the_sheet`, map a different column and then assert that `mapping().component_col` is still `Some(1)` (on Risk register, for example, set Threat and check that Asset stays). That assertion would fail if `set_column` started from `requested`.
## Lesson
[planner] When a method's point is to keep the other values, the planned test must change one value and assert that another one stayed. A test where the importer's auto-detect fallback puts the values back cannot fail.
NEXT: human
