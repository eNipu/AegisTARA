//! When "Add the sample TARA" is offered, and that its notes are translated
//! (job 229, slice 229b).

use std::sync::Arc;

use aegis_client::i18n::{Catalog, Language};
use aegis_client::sample::{can_add_sample, sample_ops};
use aegis_client::workspace::{Origin, Workspace};
use aegis_model::Methodology;

#[test]
fn an_empty_project_with_a_sample_is_offered_it() {
    for m in [
        Methodology::iso21434_r155().expect("builtin"),
        Methodology::eu_cra().expect("builtin"),
    ] {
        let ws = Workspace::empty(Arc::new(m));
        assert!(can_add_sample(ws.project()));
    }
}

#[test]
fn a_project_with_assets_is_not_offered_it() {
    let m = Arc::new(Methodology::iso21434_r155().expect("builtin"));
    let mut ws = Workspace::empty(Arc::clone(&m));
    ws.apply(sample_ops(&m, "demo", 1).expect("sample"), Origin::Edit)
        .expect("sample applies");
    assert!(ws.project().asset_count() > 0);
    assert!(!can_add_sample(ws.project()));
}

#[test]
fn a_methodology_without_a_sample_is_not_offered_it() {
    let m = Arc::new(Methodology::stride_services_cloud().expect("builtin"));
    let ws = Workspace::empty(m);
    assert_eq!(ws.project().asset_count(), 0);
    assert!(!can_add_sample(ws.project()));
}

#[test]
fn sample_notes_resolve_in_every_language() {
    for language in [Language::En, Language::Ja, Language::Pseudo] {
        let catalog = Catalog::load(language);
        for id in [
            "workbench-sample-server-only",
            "workbench-sample-not-empty",
            "workbench-sample-none",
        ] {
            assert!(!catalog.tr(id).starts_with('['), "{language:?} misses {id}");
        }
    }
}
