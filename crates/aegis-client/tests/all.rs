//! Every test file of this crate as one program: linking it once instead of
//! once per file saves most of the time of a test run. A new file needs its two
//! lines here; `scripts/ci.sh` fails when they are missing.

use std::alloc::{GlobalAlloc, Layout, System};

/// Refuses requests of more than 1 GiB. A damaged file can claim any size:
/// Linux and Windows then refuse the memory and the program ends, but macOS
/// grants it, so the mistake would go unseen there.
struct Strict;

#[global_allocator]
static ALLOCATOR: Strict = Strict;

const fn too_much(size: usize) -> bool {
    size > 1 << 30
}

// SAFETY: each call goes to the system allocator as it is, or fails with a
// null pointer, which the trait allows.
unsafe impl GlobalAlloc for Strict {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if too_much(layout.size()) {
            return std::ptr::null_mut();
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if too_much(layout.size()) {
            return std::ptr::null_mut();
        }
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, block: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if too_much(size) {
            return std::ptr::null_mut();
        }
        unsafe { System.realloc(block, layout, size) }
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        unsafe { System.dealloc(block, layout) }
    }
}

#[path = "common/fragments.rs"]
mod fragments;
#[path = "common/release_tara.rs"]
mod release_tara;
#[path = "common/zip.rs"]
mod zip;

#[path = "app_settings.rs"]
mod app_settings;
#[path = "assumptions.rs"]
mod assumptions;
#[path = "attacker_profile.rs"]
mod attacker_profile;
#[path = "attacker_types.rs"]
mod attacker_types;
#[path = "auth_origin.rs"]
mod auth_origin;
#[path = "base_links.rs"]
mod base_links;
#[path = "base_outputs.rs"]
mod base_outputs;
#[path = "base_parts.rs"]
mod base_parts;
#[path = "base_review.rs"]
mod base_review;
#[path = "base_review_added.rs"]
mod base_review_added;
#[path = "base_status.rs"]
mod base_status;
#[path = "base_structure.rs"]
mod base_structure;
#[path = "bypass_trees.rs"]
mod bypass_trees;
#[path = "canvas_words.rs"]
mod canvas_words;
#[path = "cli_report.rs"]
mod cli_report;
#[path = "combined.rs"]
mod combined;
#[path = "combined_properties.rs"]
mod combined_properties;
#[path = "command_table.rs"]
mod command_table;
#[path = "company_library.rs"]
mod company_library;
#[path = "company_library_session.rs"]
mod company_library_session;
#[path = "component_positions.rs"]
mod component_positions;
#[path = "condition_toast.rs"]
mod condition_toast;
#[path = "configuration.rs"]
mod configuration;
#[path = "connectors_and_ai.rs"]
mod connectors_and_ai;
#[path = "control_presets.rs"]
mod control_presets;
#[path = "damaged_files.rs"]
mod damaged_files;
#[path = "demo.rs"]
mod demo;
#[path = "descriptions.rs"]
mod descriptions;
#[path = "diagram.rs"]
mod diagram;
#[path = "doc_import.rs"]
mod doc_import;
#[path = "engine_compatibility.rs"]
mod engine_compatibility;
#[path = "examples.rs"]
mod examples;
#[path = "excel_import_screen.rs"]
mod excel_import_screen;
#[path = "excluded_canvas.rs"]
mod excluded_canvas;
#[path = "excluded_reasons.rs"]
mod excluded_reasons;
#[path = "explorer.rs"]
mod explorer;
#[path = "external_refs.rs"]
mod external_refs;
#[path = "figures.rs"]
mod figures;
#[path = "findings.rs"]
mod findings;
#[path = "folder.rs"]
mod folder;
#[path = "folder_recovery.rs"]
mod folder_recovery;
#[path = "fragment_library.rs"]
mod fragment_library;
#[path = "glossary_documents.rs"]
mod glossary_documents;
#[path = "golden_suite.rs"]
mod golden_suite;
#[path = "grid_edit.rs"]
mod grid_edit;
#[path = "hosted_status.rs"]
mod hosted_status;
#[path = "inspector_view.rs"]
mod inspector_view;
#[path = "item_diagram.rs"]
mod item_diagram;
#[path = "item_edits.rs"]
mod item_edits;
#[path = "item_text.rs"]
mod item_text;
#[path = "japanese_words.rs"]
mod japanese_words;
#[path = "library_insert.rs"]
mod library_insert;
#[path = "library_view.rs"]
mod library_view;
#[path = "license_file.rs"]
mod license_file;
#[path = "management_summary.rs"]
mod management_summary;
#[path = "manual_samples.rs"]
mod manual_samples;
#[path = "misuse_cases.rs"]
mod misuse_cases;
#[path = "misuse_navigation.rs"]
mod misuse_navigation;
#[path = "misuse_tables.rs"]
mod misuse_tables;
#[path = "multi_link_picker.rs"]
mod multi_link_picker;
#[path = "outline_apply.rs"]
mod outline_apply;
#[path = "outline_notes.rs"]
mod outline_notes;
#[path = "pages.rs"]
mod pages;
#[path = "pair_rationale.rs"]
mod pair_rationale;
#[path = "palette.rs"]
mod palette;
#[path = "password_login.rs"]
mod password_login;
#[path = "process_map.rs"]
mod process_map;
#[path = "properties.rs"]
mod properties;
#[path = "reduced_by.rs"]
mod reduced_by;
#[path = "reduced_by_report.rs"]
mod reduced_by_report;
#[path = "relations.rs"]
mod relations;
#[path = "release_e2e_server.rs"]
mod release_e2e_server;
#[path = "remove_loaded.rs"]
mod remove_loaded;
#[path = "report_builder.rs"]
mod report_builder;
#[path = "report_configuration.rs"]
mod report_configuration;
#[path = "report_diagram.rs"]
mod report_diagram;
#[path = "report_evidence.rs"]
mod report_evidence;
#[path = "report_language.rs"]
mod report_language;
#[path = "report_pictures.rs"]
mod report_pictures;
#[path = "reqif.rs"]
mod reqif;
#[path = "requirements.rs"]
mod requirements;
#[path = "review_folder.rs"]
mod review_folder;
#[path = "review_session.rs"]
mod review_session;
#[path = "sample_offer.rs"]
mod sample_offer;
#[path = "session.rs"]
mod session;
#[path = "settings_layout.rs"]
mod settings_layout;
#[path = "shared_fragments.rs"]
mod shared_fragments;
#[path = "shared_steps.rs"]
mod shared_steps;
#[path = "signin.rs"]
mod signin;
#[path = "signin_view.rs"]
mod signin_view;
#[path = "step_via.rs"]
mod step_via;
#[path = "system_folders.rs"]
mod system_folders;
#[path = "system_reports.rs"]
mod system_reports;
#[path = "system_templates.rs"]
mod system_templates;
#[path = "systems.rs"]
mod systems;
#[path = "systems_by_hand.rs"]
mod systems_by_hand;
#[path = "systems_view.rs"]
mod systems_view;
#[path = "table_conventions.rs"]
mod table_conventions;
#[path = "table_features.rs"]
mod table_features;
#[path = "timeline.rs"]
mod timeline;
#[path = "top_paths.rs"]
mod top_paths;
#[path = "trace_links.rs"]
mod trace_links;
#[path = "tree_edit.rs"]
mod tree_edit;
#[path = "tree_table.rs"]
mod tree_table;
#[path = "undo_every_op.rs"]
mod undo_every_op;
#[path = "undo_labels.rs"]
mod undo_labels;
#[path = "update_download.rs"]
mod update_download;
#[path = "update_fetch.rs"]
mod update_fetch;
#[path = "update_panel.rs"]
mod update_panel;
#[path = "updates.rs"]
mod updates;
#[path = "versions.rs"]
mod versions;
#[path = "view.rs"]
mod view;
