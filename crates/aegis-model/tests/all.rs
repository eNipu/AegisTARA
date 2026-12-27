//! Every test file of this crate as one program: linking it once instead of
//! once per file saves most of the time of a test run. A new file needs its two
//! lines here; `scripts/ci.sh` fails when they are missing.

mod common;
#[path = "common/fragment_oracle.rs"]
mod fragment_oracle;

#[path = "applicability.rs"]
mod applicability;
#[path = "applicability_cache.rs"]
mod applicability_cache;
#[path = "applicability_eval.rs"]
mod applicability_eval;
#[path = "applicable_domain.rs"]
mod applicable_domain;
#[path = "assumptions.rs"]
mod assumptions;
#[path = "attacker_profile.rs"]
mod attacker_profile;
#[path = "attacker_types.rs"]
mod attacker_types;
#[path = "builtin_pack.rs"]
mod builtin_pack;
#[path = "bypass_trees.rs"]
mod bypass_trees;
#[path = "catalog_pack.rs"]
mod catalog_pack;
#[path = "company_library.rs"]
mod company_library;
#[path = "conditions.rs"]
mod conditions;
#[path = "control_kinds.rs"]
mod control_kinds;
#[path = "control_presets.rs"]
mod control_presets;
#[path = "control_settings.rs"]
mod control_settings;
#[path = "control_status.rs"]
mod control_status;
#[path = "cycles.rs"]
mod cycles;
#[path = "description.rs"]
mod description;
#[path = "elements.rs"]
mod elements;
#[path = "elements_store.rs"]
mod elements_store;
#[path = "eval.rs"]
mod eval;
#[path = "eval_properties.rs"]
mod eval_properties;
#[path = "explain.rs"]
mod explain;
#[path = "item_functions.rs"]
mod item_functions;
#[path = "item_text.rs"]
mod item_text;
#[path = "library.rs"]
mod library;
#[path = "library_templates.rs"]
mod library_templates;
#[path = "methodology_pins.rs"]
mod methodology_pins;
#[path = "misuse_pack.rs"]
mod misuse_pack;
#[path = "multi_tara.rs"]
mod multi_tara;
#[path = "ops_properties.rs"]
mod ops_properties;
#[path = "pack.rs"]
mod pack;
#[path = "pack_limits.rs"]
mod pack_limits;
#[path = "pack_properties.rs"]
mod pack_properties;
#[path = "pair_rationale.rs"]
mod pair_rationale;
#[path = "parents_storage.rs"]
mod parents_storage;
#[path = "parties.rs"]
mod parties;
#[path = "party_lint.rs"]
mod party_lint;
#[path = "project.rs"]
mod project;
#[path = "properties.rs"]
mod properties;
#[path = "rating_rationale.rs"]
mod rating_rationale;
#[path = "reduced_by.rs"]
mod reduced_by;
#[path = "review_marks.rs"]
mod review_marks;
#[path = "review_targets.rs"]
mod review_targets;
#[path = "second_methodology.rs"]
mod second_methodology;
#[path = "setting_conflicts.rs"]
mod setting_conflicts;
#[path = "shared_fragments.rs"]
mod shared_fragments;
#[path = "shared_steps.rs"]
mod shared_steps;
#[path = "step_via.rs"]
mod step_via;
#[path = "store.rs"]
mod store;
#[path = "store_limits.rs"]
mod store_limits;
#[path = "store_properties.rs"]
mod store_properties;
#[path = "stride_pack.rs"]
mod stride_pack;
#[path = "system_links.rs"]
mod system_links;
#[path = "systems.rs"]
mod systems;
#[path = "systems_properties.rs"]
mod systems_properties;
#[path = "threat_goals.rs"]
mod threat_goals;
#[path = "threat_scaling.rs"]
mod threat_scaling;
#[path = "tree_nodes.rs"]
mod tree_nodes;
#[path = "vocabularies.rs"]
mod vocabularies;
#[path = "workspace.rs"]
mod workspace;
#[path = "workspace_limits.rs"]
mod workspace_limits;
#[path = "workspace_properties.rs"]
mod workspace_properties;
