VERDICT: PASS
## For the owner
What changed: New in a system's Damage scenarios, Security controls, Goals or Claims grid now adds the element at project level and links it to that system in one undo step, so the new row stays in that system's folder.
A system can be switched between Internal and External from the command palette ("Switch system internal / external", in en, ja and pseudo). The setting is stored as the `system-kind` attribute, and Internal stores nothing.
An External system shows its own icon (`external-link`), its item definition, its problems and only the folders that hold elements.
Look at: crates/aegis-client/src/explorer.rs:374-389 (`hide_empty`): this is the only code that removes nodes from the tree. It removes only top-level folders other than item definition and problems, and only when the count is exactly `Some(0)`, so an element never becomes unreachable.
crates/aegis-client/src/grid/mod.rs:340-346 (`linked`): this is the add-and-link batch that every system grid uses.
crates/aegis-workbench/src/app/workbench.rs:1242-1251: the palette arm. It acts only when a system is selected and goes through `apply_edit`, so read-only and hosted mode are respected.
Risk: low. A linter finding that would mark a hidden empty folder now marks nothing in that folder (`mark` stops at the missing node). The system's Problems folder still counts and lists it. Undo of add-and-link is checked byte for byte. The External flag surviving remove + undo is tested. With no system selected the project bytes stay the same (workbench test). Goals and Claims take the same `linked` path but are not tested separately; the prompt asked for tests on Damage and Controls only.
View: git -C factory/worktrees/210-system-folders diff 4a1b40f06d3bd0103ccf2e572ab5fe1025eb5c3d..HEAD
## Findings
- none. Each "Done when" item is met by a test that would fail without the change:
  - The Batch-of-two assertion, the S-not-T rows, the system element row and the project count +1 would all fail without `linked`.
  - The icon and the hand-written folder lists would fail without `hide_empty`, and the Internal list proves nothing is hidden for an Internal system.
  - The workbench test checks the icon before the toggle, after it and after undo, and checks that the bytes do not change with Root selected.
## Lesson
none
NEXT: human
