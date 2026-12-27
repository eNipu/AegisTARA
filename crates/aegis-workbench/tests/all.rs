//! Every test file of this crate as one program: linking it once instead of
//! once per file saves most of the time of a test run. A new file needs its two
//! lines here; `scripts/ci.sh` fails when they are missing.

#[path = "app_settings_view.rs"]
mod app_settings_view;
#[path = "base_inheritance_view.rs"]
mod base_inheritance_view;
#[path = "base_review_view.rs"]
mod base_review_view;
#[path = "command_wiring.rs"]
mod command_wiring;
#[path = "company_library_view.rs"]
mod company_library_view;
#[path = "convert.rs"]
mod convert;
#[path = "convert_fixtures.rs"]
mod convert_fixtures;
#[path = "convert_versions.rs"]
mod convert_versions;
#[path = "excel_import_view.rs"]
mod excel_import_view;
#[path = "explorer_view.rs"]
mod explorer_view;
#[path = "external_refs_editor.rs"]
mod external_refs_editor;
#[path = "figures_view.rs"]
mod figures_view;
#[path = "findings_view.rs"]
mod findings_view;
#[path = "folder_view.rs"]
mod folder_view;
#[path = "fragment_library_view.rs"]
mod fragment_library_view;
#[path = "hosted_edit.rs"]
mod hosted_edit;
#[path = "hosted_leave.rs"]
mod hosted_leave;
#[path = "inspector_view.rs"]
mod inspector_view;
#[path = "item_lists_view.rs"]
mod item_lists_view;
#[path = "item_schematic_view.rs"]
mod item_schematic_view;
#[path = "item_text_view.rs"]
mod item_text_view;
#[path = "local.rs"]
mod local;
#[path = "many_rows.rs"]
mod many_rows;
#[path = "markdown_editor_view.rs"]
mod markdown_editor_view;
#[path = "misuse_cases_view.rs"]
mod misuse_cases_view;
#[path = "navigate_view.rs"]
mod navigate_view;
#[path = "palette_view.rs"]
mod palette_view;
#[path = "picker_view.rs"]
mod picker_view;
#[path = "read_only.rs"]
mod read_only;
#[path = "release_e2e.rs"]
mod release_e2e;
#[path = "review_views.rs"]
mod review_views;
#[path = "sample.rs"]
mod sample;
#[path = "screen_reader.rs"]
mod screen_reader;
#[path = "server_projects.rs"]
mod server_projects;
#[path = "server_sample.rs"]
mod server_sample;
#[path = "start_local.rs"]
mod start_local;
#[path = "start_server.rs"]
mod start_server;
#[path = "suggestions_view.rs"]
mod suggestions_view;
#[path = "system_templates_view.rs"]
mod system_templates_view;
#[path = "table_edit_view.rs"]
mod table_edit_view;
#[path = "table_view.rs"]
mod table_view;
#[path = "theme.rs"]
mod theme;
#[path = "trace_links_editor.rs"]
mod trace_links_editor;
#[path = "update_view.rs"]
mod update_view;
#[path = "v3_workbench_ui.rs"]
mod v3_workbench_ui;
#[path = "versions_hosted.rs"]
mod versions_hosted;
#[path = "versions_view.rs"]
mod versions_view;
#[path = "window.rs"]
mod window;
#[path = "window_words.rs"]
mod window_words;
