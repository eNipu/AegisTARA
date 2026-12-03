Commit: pending Show and remember attack tree table mode (152b)
Files:
- crates/aegis-client/src/settings.rs
- crates/aegis-client/locales/en/main.ftl
- crates/aegis-client/locales/ja/main.ftl
- crates/aegis-client/locales/pseudo/main.ftl
- crates/aegis-workbench/src/app/mod.rs
- crates/aegis-workbench/src/app/table_tab.rs
- crates/aegis-workbench/src/app/files.rs
- crates/aegis-workbench/src/app/tree_folder_tab.rs
- crates/aegis-workbench/src/app/workbench.rs
- crates/aegis-workbench/tests/table_view.rs
Done when:
1. Attack Trees opens with a reversible mode toggle, table state follows project edits, and a tree row opens the canvas — `cargo test --locked -p aegis-workbench --test table_view tree_folder` (deferred to Taktfab verification)
2. Mode and visible columns restore from the same user settings path, a separate path keeps defaults, and ID cannot be hidden — `cargo test --locked -p aegis-workbench --test table_view tree_folder` (deferred to Taktfab verification)
Notes:
- Audited all 10 allowed files against the 152b specification after the prior builder hit its provider usage limit.
- Polished condition chip rendering in `TreeFolderTab` to stop click propagation, fall back to `chip.label` when `visual_id` is empty, and omit the redundant empty text child when chips are present.
- Per Taktfab Driver Runtime Note, formatting, unsigned commit creation, and `factory/verify.py` verification are handled automatically by Taktfab upon completion.
NEXT: reviewer

## Rework (1.2)

152b pending NEXT: reviewer
[66 tool calls]


## Rework 2
- Fixed `Workbench::open`, `edit_tree_table_preferences`, and `changed_skipping` in `crates/aegis-workbench/src/app/workbench.rs` to resolve `ExplorerKey::Folder(Owner::Project, Folder::Trees)` via `tree_folder_content` when `ExplorerIndex` (which places `Folder::Trees` in `OWNER_TREE` and only synthesizes the project-level step in `TaraSteps` mode) does not have a `PROJECT_TREE` entry for it.
- Both `tree_folder_preferences_restore_and_protect_id` and `tree_folder_refreshes_comment_and_opens_canvas` now open and refresh the project-level Attack Trees folder tab properly.

## Rework 3
- Tightened redundant expression structure in `crates/aegis-workbench/src/app/tree_folder_tab.rs`, `crates/aegis-workbench/src/app/workbench.rs`, and `crates/aegis-workbench/tests/table_view.rs` without changing any behavior or test assertions, bringing the total diff size comfortably under the 560-line gate cap.
NEXT: reviewer
