VERDICT: PASS
## For the owner
What changed: a new hidden element kind "base link" (BL, file base-links) is added to the kind table, ready for slice 212b to store base values in a project.
Library pack tree nodes can now carry an optional stable key; the pack check refuses a malformed key or the same key twice in one item, and the demo ECU base tree's 10 nodes got keys (hash recomputed, version still 1.1.0).
New `aegis-client::base::base_parts` lists a system template's parts (components, interfaces, assets, threats, tree nodes) with their base values; nothing is written into a project yet.
Look at: crates/aegis-client/src/base.rs:176-195 (`push_nodes`: the pre-order walk and the `@`, `@0`, `@0.0` index paths that 212b-212d will match on; checked by `parts_without_keys_use_index_paths`);
crates/aegis-model/src/library.rs:789-798 (node key check, per item, in `check_tree`);
crates/aegis-model/src/element.rs:243-263 (the new row in `KINDS`: snapshot, op log and every "remove links" sweep in commands.rs now also visit base links; they have no links, so the sweeps find nothing).
Risk: low. The new kind joins `ElementKind::ALL`, which commands.rs uses only to find links to remove (base links hold `max_links: 0`); no workbench code iterates all kinds, so it does not show in the GUI. The demo pack's content and hash change under the same pack_version 1.1.0, as the prompt asked; the job 211 tests (system_templates) still pass per the gate. Node keys are capped at 24 chars by `is_template_key`; error text cuts pack keys at 64 chars.
View: git -C factory/worktrees/212-base-inheritance diff d05c2a69c4852805f716f79452eb8ba528a1b447..HEAD
## Findings
- none blocking. Note: the unknown-property/kind/category and "a base value is too long" error paths in base.rs have no test; the prompt did not ask for one. 212b should add one when it writes links.
## Lesson
none
NEXT: human
