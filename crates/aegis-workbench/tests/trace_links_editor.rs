//! GPUI coverage for the directed trace link editor (076c).
#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::{rc::Rc, sync::Arc};

use aegis_client::{
    commands::Edit,
    i18n::{Catalog, Language},
    settings::Appearance,
};
use aegis_model::{
    ConditionId, ElementRef, Methodology, Op, PartyId, PartyKind, Project, Provenance, SourceStamp,
};
use aegis_workbench::app::{Workbench, apply_appearance, bind_all};
use gpui::{AppContext, Entity, Modifiers, TestAppContext, VisualTestContext};

const DECLARED: &str = "derived-from";
const CUSTOM: &str = "bench_trace-2";

fn project() -> (Project, ConditionId, PartyId, ConditionId) {
    let pack = r#"{
        "format": "aegis-methodology-pack", "version": 1,
        "methodology": {
            "key": "tiny", "version": "1", "label": "Tiny",
            "impact_categories": [{"key":"harm", "label":"Harm", "levels":[
                {"key":"low","label":"Low"},{"key":"high","label":"High"}
            ], "risk_matrix":[["low","high"],["high","high"]]}],
            "properties":[{"key":"i","label":"I"}],
            "threat_categories":[{"key":"t","label":"T","violates":["i"]}],
            "catalog_schemes":[{"key":"s","label":"S","syntax":{
                "prefix":"","required":1,"segments":[{"min":1,"max":9}]
            }}],
            "feasibility_levels":[{"key":"low","label":"Low"},{"key":"high","label":"High"}],
            "risk_levels":[{"key":"low","label":"Low"},{"key":"high","label":"High"}],
            "trace_relations":[{"key":"derived-from","label":"Derived from"}],
            "translations":{"ja":{"trace_relations":{"derived-from":"派生元"}}}
        }
    }"#;
    let mut project = Project::new(Arc::new(
        Methodology::read_pack(pack.as_bytes()).expect("pack"),
    ));
    let source = ConditionId::new_v7();
    let spare = ConditionId::new_v7();
    let party = PartyId::new_v7();
    for (id, name) in [(source, "Bench harness"), (spare, "Spare rig")] {
        project
            .apply(Op::AddCondition {
                id,
                name: name.into(),
                description: "Setup".into(),
                present: true,
                provenance: Provenance::human("fixture", 1),
            })
            .expect("condition");
    }
    project
        .apply(Op::AddParty {
            id: party,
            name: "Tier1 Supplier".into(),
            kind: PartyKind::Supplier,
            provenance: Provenance::human("fixture", 2),
        })
        .expect("party");
    (project, source, party, spare)
}

fn click(cx: &mut VisualTestContext, selector: &str) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let bounds = cx
        .debug_bounds(selector.to_owned().leak())
        .unwrap_or_else(|| panic!("missing {selector}"));
    cx.simulate_click(bounds.center(), Modifiers::default());
    cx.run_until_parked();
}

fn visible(cx: &mut VisualTestContext, selector: &str) -> bool {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.debug_bounds(selector.to_owned().leak()).is_some()
}

fn type_into(cx: &mut VisualTestContext, selector: &str, value: &str) {
    click(cx, selector);
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    });
    cx.simulate_input(value);
    cx.run_until_parked();
}

fn saved(
    wb: &Entity<Workbench>,
    cx: &VisualTestContext,
    from: ElementRef,
    to: ElementRef,
    kind: &str,
    suspect: bool,
) -> SourceStamp {
    cx.read_entity(wb, |w, _| {
        let project = w.workspace().project();
        let link = project.trace_link(from, to).expect("directed link");
        assert_eq!(&*link.kind, kind);
        assert!(project.trace_link(to, from).is_none());
        assert_eq!(project.is_suspect(from, to), suspect);
        link.confirmed.clone()
    })
}

#[gpui::test]
fn edits_and_confirms_directed_trace_evidence(cx: &mut TestAppContext) {
    let (project, condition, party, spare) = project();
    let from = ElementRef::Condition(condition);
    let to = ElementRef::Party(party);
    let spare_target = ElementRef::Condition(spare);
    let initial_stamp = project.source_stamp(from);

    cx.update(|cx| {
        gpui_component::init(cx);
        bind_all(cx);
    });
    let catalog = Rc::new(Catalog::load(Language::Ja));
    let (wb, cx) = cx.add_window_view(|window, cx| {
        apply_appearance(Appearance::Light, window, cx);
        Workbench::new(Rc::clone(&catalog), Appearance::Light, None, window, cx)
    });
    wb.update_in(cx, |w, window, cx| {
        w.show_project(project, "Trace links test", None, window, cx);
        w.run("show-traceability", window, cx);
    });

    click(cx, "trace-mode-links");
    type_into(cx, "trace-links-source-search", "bench harness");
    click(cx, &format!("trace-links-source-{from:?}"));
    click(cx, "trace-links-add");
    type_into(cx, "trace-links-target-search", "bench harness");
    assert!(!visible(cx, &format!("trace-links-target-{from:?}")));
    click(cx, "trace-links-apply");
    assert_eq!(
        cx.read_entity(&wb, |w, _| w.note().map(str::to_owned)),
        Some(catalog.tr("trace-links-pick-target"))
    );
    cx.read_entity(&wb, |w, _| {
        assert_eq!(w.workspace().project().trace_links().len(), 0)
    });

    type_into(cx, "trace-links-target-search", "tier1 supplier");
    click(cx, &format!("trace-links-target-{to:?}"));
    type_into(cx, "trace-links-kind", "INVALID");
    click(cx, "trace-links-apply");
    assert!(visible(cx, "trace-links-kind"));
    cx.read_entity(&wb, |w, _| {
        assert!(w.note().is_some());
        assert!(w.workspace().project().trace_link(from, to).is_none());
    });
    click(cx, "trace-links-choice-派生元");
    click(cx, "trace-links-apply");
    assert_eq!(saved(&wb, cx, from, to, DECLARED, false), initial_stamp);
    assert!(visible(cx, "trace-links-value-派生元"));

    click(cx, "trace-links-add");
    type_into(cx, "trace-links-target-search", "tier1 supplier");
    click(cx, &format!("trace-links-target-{to:?}"));
    type_into(cx, "trace-links-kind", CUSTOM);
    click(cx, "trace-links-apply");
    assert_eq!(
        cx.read_entity(&wb, |w, _| w.note().map(str::to_owned)),
        Some(catalog.tr("trace-links-duplicate"))
    );
    saved(&wb, cx, from, to, DECLARED, false);
    click(cx, "trace-links-cancel");

    click(cx, "trace-links-edit");
    type_into(cx, "trace-links-kind", CUSTOM);
    assert!(!visible(cx, "trace-links-target-search"));
    click(cx, "trace-links-apply");
    assert_eq!(saved(&wb, cx, from, to, CUSTOM, false), initial_stamp);
    assert!(visible(cx, &format!("trace-links-value-{CUSTOM}")));

    click(cx, "trace-links-edit");
    type_into(cx, "trace-links-kind", "draft-key");
    wb.update(cx, |w, cx| {
        assert!(w.apply_edit(
            &Edit::SetTraceLink {
                from,
                to,
                kind: Some(DECLARED.into())
            },
            cx,
        ));
    });
    click(cx, "trace-links-apply");
    assert_eq!(
        cx.read_entity(&wb, |w, _| w.note().map(str::to_owned)),
        Some(catalog.tr("trace-links-changed"))
    );
    saved(&wb, cx, from, to, DECLARED, false);
    click(cx, "trace-links-cancel");
    wb.update_in(cx, |w, window, cx| w.run("undo", window, cx));

    wb.update(cx, |w, cx| {
        assert!(w.apply_edit(
            &Edit::SetDescription {
                target: from,
                text: "Updated setup".into()
            },
            cx
        ));
    });
    let changed_stamp = cx.read_entity(&wb, |w, _| w.workspace().project().source_stamp(from));
    assert_ne!(changed_stamp.description, initial_stamp.description);
    assert_eq!(changed_stamp.element, initial_stamp.element);
    assert_eq!(saved(&wb, cx, from, to, CUSTOM, true), initial_stamp);
    let suspect_label = format!("trace-links-status-{}", catalog.tr("trace-suspect"));
    let confirmed_label = format!("trace-links-status-{}", catalog.tr("trace-confirmed"));
    assert!(visible(cx, &suspect_label));

    click(cx, "trace-links-edit");
    type_into(cx, "trace-links-kind", DECLARED);
    wb.update(cx, |w, cx| w.set_read_only(Some("Locked".into()), cx));
    click(cx, "trace-links-apply");
    assert!(visible(cx, "trace-links-kind"));
    assert_eq!(saved(&wb, cx, from, to, CUSTOM, true), initial_stamp);
    click(cx, "trace-links-cancel");
    click(cx, "trace-links-confirm");
    click(cx, "trace-links-remove");
    click(cx, "trace-links-add");
    assert!(!visible(cx, "trace-links-kind"));
    assert!(visible(cx, &suspect_label));
    assert_eq!(saved(&wb, cx, from, to, CUSTOM, true), initial_stamp);

    wb.update(cx, |w, cx| w.set_read_only(None, cx));
    click(cx, "trace-links-confirm");
    assert_eq!(saved(&wb, cx, from, to, CUSTOM, false), changed_stamp);
    assert!(visible(cx, &confirmed_label));
    wb.update_in(cx, |w, window, cx| w.run("undo", window, cx));
    assert_eq!(saved(&wb, cx, from, to, CUSTOM, true), initial_stamp);
    assert!(visible(cx, &suspect_label));
    wb.update_in(cx, |w, window, cx| w.run("redo", window, cx));
    assert_eq!(saved(&wb, cx, from, to, CUSTOM, false), changed_stamp);

    click(cx, "trace-links-remove");
    cx.read_entity(&wb, |w, _| {
        assert!(w.workspace().project().trace_link(from, to).is_none())
    });
    wb.update_in(cx, |w, window, cx| w.run("undo", window, cx));
    assert_eq!(saved(&wb, cx, from, to, CUSTOM, false), changed_stamp);

    click(cx, "trace-links-add");
    type_into(cx, "trace-links-target-search", "spare rig");
    click(cx, &format!("trace-links-target-{spare_target:?}"));
    type_into(cx, "trace-links-kind", DECLARED);
    wb.update(cx, |w, cx| {
        assert!(w.apply_edit(&Edit::RemoveCondition { condition: spare }, cx));
    });
    click(cx, "trace-links-apply");
    assert!(visible(cx, "trace-links-kind"));
    assert_eq!(
        cx.read_entity(&wb, |w, _| w.note().map(str::to_owned)),
        Some(catalog.tr("trace-links-invalid-endpoints"))
    );
    cx.read_entity(&wb, |w, _| {
        let project = w.workspace().project();
        assert!(project.condition_idx(&spare).is_none());
        assert!(project.trace_link(from, spare_target).is_none());
        assert_eq!(project.trace_links().len(), 1);
    });
    click(cx, "trace-links-cancel");
}
