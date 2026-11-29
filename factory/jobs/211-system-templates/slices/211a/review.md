VERDICT: PASS
## For the owner
What changed: library packs can now hold "system templates", a new item kind `system` that lists yes/no and multi-choice integration properties, components with interfaces, assets and threats, and links to a base attack tree whose branches say which answers they `need`.
Every new field is capped and checked when a pack loads. The demo pack (now 1.1.0) gains the "ECU" template and its 10-node base tree "ecu-base".
The library tree panel hides templates, and inserting one as a tree is refused with a plain message.
Look at:
- crates/aegis-model/src/library.rs `check_templates` (diff ~L519-560): the cross-item rules. A threat's tree must be a `Tree` item, every `needs` key must be a switch of each template that uses the tree, and a tree with `needs` that no template uses is refused. This is the part 211b relies on.
- crates/aegis-model/src/library.rs `check_template`: caps and key/name rules, plus a private cap `MAX_ASSET_PROPERTIES = 32` the builder added so an asset's property list has a limit (the prompt named none). The cap is reasonable and makes the pack safer.
- crates/aegis-client/src/library.rs `refresh`: templates are dropped from search hits. Facet counts still come from the whole index, so a third-party template that has facets would add to the counts while staying hidden. The demo template has no facets, as the prompt said.
Risk: low. The format change only adds fields, and they are skipped when empty. A test pins the hash of an older-style pack to the value printed before the change (`a_pack_without_templates_keeps_its_hash`), so old packs keep their bytes and hash. No other crate matches on `ItemKind` or builds `ItemNode`/`LibraryItem` literals (checked with grep), so other crates still compile. Error texts are all fixed strings. The id lookup `HashMap` is only used for lookups, never iterated, so output stays deterministic. The worst-case check cost (5000 items x 64 threats x 256 nodes) is bounded by the existing caps.
View: git -C factory/worktrees/211-system-templates diff 730ebb0c3635834ed57c3ccf119d4fd22c2e7291..HEAD
## Findings
- none blocking. Every "Done when" item is met, and each has a test that would fail without the change:
  - The hash literal was pinned before the change.
  - The demo test checks the exact switch list and the 10 nodes.
  - Each of the 21 template tests changes one thing in a valid pack and checks the exact error.
  - The row count of 13 (out of 14 items) proves the template is hidden.
  - The insert test would succeed without the `System` guard, so it would fail.
- Interface `needs` entries get no separate text check. Each must be a switch key, and switch keys are already checked, so this is safe.
## Lesson
none
NEXT: human
