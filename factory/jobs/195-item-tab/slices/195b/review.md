VERDICT: PASS
## For the owner
What changed: five new edits for the item editor: add a component straight into a system, add a trust boundary around chosen components, and add, rename or remove a function. Each one is a single undo step.
The item diagram now draws one owner at a time: the whole project, one system, or the components in no system. The workbench passes the tab's owner.
New lists for the Item definition tab (text sections, functions, assumptions). Reports now turn `@` mentions into plain "ID name" labels, so no `aegis:` link reaches a customer document.
Look at: crates/aegis-client/src/item_diagram.rs:107-117 — a boundary that crosses systems is drawn in each system with only that system's members. The test checks that the boundary appears or not, but cannot see which members it holds (`ItemDiagram` exposes counts only).
crates/aegis-client/src/commands.rs:2755-2775 (`RemoveFunction`) — removes the function's attributes and links, and other items' links to it, in one step. The undo test checks that the project comes back exactly.
crates/aegis-client/src/report/doc.rs:347-355 — the Japanese translation path also strips mentions, but no test covers that path. Only the English path is tested.
Risk: low. A system diagram leaves out flows that cross to another system, by design. Mention stripping in reports covers only descriptions (`description_of`), which the prompt names as the only place reports read them. Checked by item_edits (5 tests), the new report test and the existing workbench UI tests.
View: git -C factory/worktrees/195-item-tab diff e77f83b7a0058a964e0050acfe0d8f7f1b021344..HEAD
## Findings
- none blocking. Optional follow-up: crates/aegis-client/tests/report_builder.rs:658 tests only the English report. A Japanese-translation case with a mention would cover the second return in `description_of`.
- Optional: crates/aegis-client/src/item_diagram.rs:145-148 rebuilds `ids` through `component_id(c)` with `filter_map`. If that lookup ever returned `None`, the boxes would get the wrong labels. Taking the ID from `components()` when building `comps` would avoid this. Not reachable today.
## Lesson
none
NEXT: human
