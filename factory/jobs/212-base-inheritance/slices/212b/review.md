VERDICT: PASS
## For the owner
What changed: making a system from a template now also records, for each of its 19 parts (component, 5 interfaces, 2 assets, threat, 10 attack tree steps), a hidden "base link" naming the template part, the element made from it and the template's original values.
Removing the system removes those links in the same undo step; removing one tree step keeps its link (later slices use it).
The tree builder now notes each step it makes by key or index path, so the links can find their steps.
Look at:
- crates/aegis-client/src/templates.rs:276-302 — matching each base part to the element made for it; a part with no match refuses the whole derive. Interfaces are matched by (component name, interface name), nodes by key within their threat's tree.
- crates/aegis-client/src/library.rs:325-345 — node path naming ("@", "@0", "@0.1") must match `base_parts` in base.rs:178-194; it does, but only keyed nodes are exercised by the demo pack.
- crates/aegis-client/src/base.rs:355-372 — Remove system picks links by the `system` attribute text; links of other systems are left alone.
Risk: low. A template tree step with no key falls back to its index path; the scheme is the same in both places but no test uses an unkeyed step. Shared steps (LinkTreeNode) are not recorded, but templates build trees with default options, which never share. Checked by the 5 new tests (19 links with hand-written values, target names live element of its kind, undo byte-equality after derive, after Remove system and after removing a step, save/load, workspace files and op codec round trips) and unchanged base_parts/system_templates/library_insert suites.
View: git -C factory/worktrees/212-base-inheritance diff e6f2e44441ed4d6c5995af12d8734fe672404217..HEAD
## Findings
none. Every "Done when" item is met and tested: `derive_writes_19_links` fails if links are missing, mis-targeted or carry wrong values; `remove_system_removes_links_and_undo_restores` fails without the commands.rs line (links would remain); `links_round_trip` checks the `systems/main/base-links.json` file. Extra `"a base part has no name"` error in link_ops is a small defensive branch, not scope creep. `NodeParts` type alias was needed for clippy.
## Lesson
none
NEXT: human
