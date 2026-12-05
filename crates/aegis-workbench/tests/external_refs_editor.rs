//! Headless GPUI tests for the Traceability external references editor (076b).
#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::rc::Rc;
use std::sync::Arc;

use aegis_client::commands::Edit;
use aegis_client::i18n::{Catalog, Language};
use aegis_client::settings::Appearance;
use aegis_model::{
    ConditionId, ElementRef, ExternalRef, ExternalSystem, Methodology, Op, PartyId, PartyKind,
    Project, Provenance,
};
use aegis_workbench::app::{ExternalRefsEditor, TraceTab, Workbench, apply_appearance, bind_all};
use gpui::{AppContext, Entity, TestAppContext, VisualTestContext};

fn prov() -> Provenance {
    Provenance::human("ext-ref-test", 1_792_956_600_000)
}

fn open_workbench(cx: &mut TestAppContext) -> (Entity<Workbench>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        bind_all(cx);
    });
    let catalog = Rc::new(Catalog::load(Language::En));
    let (wb, vcx) = cx.add_window_view(|window, cx| {
        apply_appearance(Appearance::Light, window, cx);
        Workbench::new(catalog, Appearance::Light, None, window, cx)
    });
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    (wb, vcx)
}

fn open_external_refs_editor(
    wb: &Entity<Workbench>,
    vcx: &mut VisualTestContext,
) -> (Entity<TraceTab>, Entity<ExternalRefsEditor>) {
    wb.update_in(vcx, |w, window, cx| w.run("show-traceability", window, cx));
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    let tab = vcx.read_entity(wb, |w, _| w.trace_tab().cloned().expect("trace tab"));
    tab.update_in(vcx, |t, window, cx| t.set_external_refs_mode(window, cx));
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    let editor = vcx.read_entity(&tab, |t, _| {
        t.external_refs_editor()
            .cloned()
            .expect("external refs editor")
    });
    (tab, editor)
}

fn ref_item(
    system: ExternalSystem,
    key: &str,
    title: &str,
    url: &str,
    synced_ms: Option<u64>,
) -> ExternalRef {
    ExternalRef {
        system,
        key: key.into(),
        title: title.into(),
        url: url.into(),
        synced_ms,
    }
}

#[gpui::test]
fn external_refs_editor_search_edit_cancel_invalid_remove_and_undo(cx: &mut TestAppContext) {
    let m = Arc::new(Methodology::iso21434_r155().expect("builtin"));
    let mut project = Project::new(m);
    let cond = ConditionId::new_v7();
    let party = PartyId::new_v7();
    project
        .apply(Op::AddCondition {
            id: cond,
            name: "Bench harness".into(),
            description: "Lab setup".into(),
            present: true,
            provenance: prov(),
        })
        .expect("condition");
    project
        .apply(Op::AddParty {
            id: party,
            name: "Tier1 Supplier".into(),
            kind: PartyKind::Supplier,
            provenance: prov(),
        })
        .expect("party");

    // Seed two saved references on the condition, both with recorded sync timestamps.
    let first = ref_item(
        ExternalSystem::Jira,
        "SEC-1",
        "Initial title",
        "https://tracker.example/SEC-1",
        Some(1_700_000_000_111),
    );
    let second = ref_item(
        ExternalSystem::Polarion,
        "POL-2",
        "Independent row",
        "https://polarion.example/POL-2",
        Some(1_700_000_000_222),
    );
    project
        .apply(Op::SetExternalRefs {
            target: ElementRef::Condition(cond),
            refs: vec![first.clone(), second.clone()].into(),
            provenance: prov(),
        })
        .expect("seed refs");

    let (wb, vcx) = open_workbench(cx);
    wb.update_in(vcx, |w, window, cx| {
        w.show_project(project, "External refs test", None, window, cx);
    });
    let (_tab, editor) = open_external_refs_editor(&wb, vcx);

    // Search finds condition, party, and handles empty results.
    editor.update_in(vcx, |e, window, cx| {
        e.set_search_query("bench harness", window, cx);
    });
    vcx.read_entity(&editor, |e, _| {
        assert!(
            e.matches()
                .iter()
                .any(|(t, _)| *t == ElementRef::Condition(cond))
        );
    });
    editor.update_in(vcx, |e, window, cx| {
        e.set_search_query("tier1 supplier", window, cx);
    });
    vcx.read_entity(&editor, |e, _| {
        assert!(
            e.matches()
                .iter()
                .any(|(t, _)| *t == ElementRef::Party(party))
        );
    });
    editor.update_in(vcx, |e, window, cx| {
        e.set_search_query("definitely-no-such-owner", window, cx);
    });
    vcx.read_entity(&editor, |e, _| {
        assert!(e.matches().is_empty());
    });

    // Select condition and add a third row with surrounding whitespace (trimmed, synced_ms = None).
    editor.update(vcx, |e, cx| e.select_owner(ElementRef::Condition(cond), cx));
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(editor.update_in(vcx, |e, window, cx| e.start_draft(None, window, cx)));
    editor.update_in(vcx, |e, window, cx| {
        e.set_draft(
            ExternalSystem::Jama,
            "  JAM-3  ",
            "  Added item  ",
            "  https://jama.example/3  ",
            window,
            cx,
        );
    });
    assert!(editor.update(vcx, |e, cx| e.apply_draft(cx)));
    vcx.update(|window, cx| window.draw(cx).clear(cx));

    let added = ref_item(
        ExternalSystem::Jama,
        "JAM-3",
        "Added item",
        "https://jama.example/3",
        None,
    );
    vcx.read_entity(&wb, |w, _| {
        assert_eq!(
            w.workspace()
                .project()
                .external_refs(ElementRef::Condition(cond)),
            [first.clone(), second.clone(), added.clone()]
        );
    });

    // Edit row 0 with identical trimmed content -> preserves its original synced_ms.
    assert!(editor.update_in(vcx, |e, window, cx| e.start_draft(Some(0), window, cx)));
    editor.update_in(vcx, |e, window, cx| {
        e.set_draft(
            ExternalSystem::Jira,
            " SEC-1 ",
            " Initial title ",
            " https://tracker.example/SEC-1 ",
            window,
            cx,
        );
    });
    assert!(editor.update(vcx, |e, cx| e.apply_draft(cx)));
    vcx.read_entity(&wb, |w, _| {
        assert_eq!(
            w.workspace()
                .project()
                .external_refs(ElementRef::Condition(cond))[0]
                .synced_ms,
            Some(1_700_000_000_111)
        );
    });

    // Edit row 0 title -> clears row 0 synced_ms, preserves row 1 and row 2 untouched.
    assert!(editor.update_in(vcx, |e, window, cx| e.start_draft(Some(0), window, cx)));
    editor.update_in(vcx, |e, window, cx| {
        e.set_draft(
            ExternalSystem::Jira,
            "SEC-1",
            "Updated title",
            "https://tracker.example/SEC-1",
            window,
            cx,
        );
    });
    assert!(editor.update(vcx, |e, cx| e.apply_draft(cx)));
    vcx.update(|window, cx| window.draw(cx).clear(cx));

    let updated_first = ref_item(
        ExternalSystem::Jira,
        "SEC-1",
        "Updated title",
        "https://tracker.example/SEC-1",
        None,
    );
    let after_edit = vec![updated_first.clone(), second.clone(), added.clone()];
    vcx.read_entity(&wb, |w, _| {
        assert_eq!(
            w.workspace()
                .project()
                .external_refs(ElementRef::Condition(cond)),
            after_edit.as_slice()
        );
    });

    // Cancel discards the draft without mutating the project.
    assert!(editor.update_in(vcx, |e, window, cx| e.start_draft(Some(1), window, cx)));
    editor.update_in(vcx, |e, window, cx| {
        e.set_draft(ExternalSystem::Url, "X-9", "Discarded", "", window, cx);
    });
    editor.update(vcx, |e, cx| e.cancel_draft(cx));
    vcx.read_entity(&editor, |e, _| assert!(!e.has_draft()));
    vcx.read_entity(&wb, |w, _| {
        assert_eq!(
            w.workspace()
                .project()
                .external_refs(ElementRef::Condition(cond)),
            after_edit.as_slice()
        );
    });

    // Invalid URL is rejected and keeps the draft open with an error.
    assert!(editor.update_in(vcx, |e, window, cx| e.start_draft(None, window, cx)));
    editor.update_in(vcx, |e, window, cx| {
        e.set_draft(
            ExternalSystem::Url,
            "BAD-1",
            "Bad link",
            "javascript:alert(1)",
            window,
            cx,
        );
    });
    assert!(!editor.update(vcx, |e, cx| e.apply_draft(cx)));
    vcx.read_entity(&editor, |e, _| {
        assert!(e.has_draft());
        assert!(e.draft_error().is_some());
    });
    editor.update(vcx, |e, cx| e.cancel_draft(cx));

    // Remove row 0, then one undo restores all three rows.
    assert!(editor.update(vcx, |e, cx| e.remove_ref(0, cx)));
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    vcx.read_entity(&wb, |w, _| {
        assert_eq!(
            w.workspace()
                .project()
                .external_refs(ElementRef::Condition(cond)),
            [second.clone(), added.clone()]
        );
    });
    wb.update_in(vcx, |w, window, cx| w.run("undo", window, cx));
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    vcx.read_entity(&editor, |e, _| {
        assert_eq!(e.saved_refs(), after_edit.as_slice());
    });
    vcx.read_entity(&wb, |w, _| {
        assert_eq!(
            w.workspace()
                .project()
                .external_refs(ElementRef::Condition(cond)),
            after_edit.as_slice()
        );
    });

    // Read-only keeps search and saved rows visible but rejects mutations.
    wb.update(vcx, |w, cx| {
        w.set_read_only(Some("Read-only fixture".into()), cx);
    });
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    vcx.read_entity(&editor, |e, _| {
        assert!(e.read_only());
        assert_eq!(e.saved_refs(), after_edit.as_slice());
    });
    assert!(!editor.update_in(vcx, |e, window, cx| e.start_draft(None, window, cx)));
    assert!(!editor.update_in(vcx, |e, window, cx| e.start_draft(Some(0), window, cx)));
    assert!(!editor.update(vcx, |e, cx| e.remove_ref(0, cx)));
    vcx.read_entity(&wb, |w, _| {
        assert_eq!(
            w.workspace()
                .project()
                .external_refs(ElementRef::Condition(cond)),
            after_edit.as_slice()
        );
    });
}

#[gpui::test]
fn external_refs_editor_search_beyond_40_and_stale_or_deleted_owner_guards(
    cx: &mut TestAppContext,
) {
    let m = Arc::new(Methodology::iso21434_r155().expect("builtin"));
    let mut project = Project::new(Arc::clone(&m));
    for i in 0..45 {
        project
            .apply(Op::AddCondition {
                id: ConditionId::new_v7(),
                name: format!("Filler condition {i:02}").into(),
                description: String::new().into(),
                present: true,
                provenance: prov(),
            })
            .expect("filler");
    }
    let deep = ConditionId::new_v7();
    project
        .apply(Op::AddCondition {
            id: deep,
            name: "Zeta Sentinel".into(),
            description: String::new().into(),
            present: true,
            provenance: prov(),
        })
        .expect("deep condition");
    let party = PartyId::new_v7();
    project
        .apply(Op::AddParty {
            id: party,
            name: "Transient Partner".into(),
            kind: PartyKind::Other,
            provenance: prov(),
        })
        .expect("party");

    let (wb, vcx) = open_workbench(cx);
    wb.update_in(vcx, |w, window, cx| {
        w.show_project(project, "Deep search test", None, window, cx);
    });
    let (_tab, editor) = open_external_refs_editor(&wb, vcx);

    // Unfiltered search caps at 40, hiding the 46th owner; specific search finds it.
    vcx.read_entity(&editor, |e, _| {
        assert_eq!(e.matches().len(), 40);
        assert!(
            !e.matches()
                .iter()
                .any(|(t, _)| *t == ElementRef::Condition(deep))
        );
    });
    editor.update_in(vcx, |e, window, cx| {
        e.set_search_query("zeta sentinel", window, cx);
    });
    vcx.read_entity(&editor, |e, _| {
        assert_eq!(e.matches().len(), 1);
        assert_eq!(e.matches()[0].0, ElementRef::Condition(deep));
    });

    // Stale baseline guard: concurrent external ref change blocks applying an older draft.
    editor.update(vcx, |e, cx| e.select_owner(ElementRef::Condition(deep), cx));
    assert!(editor.update_in(vcx, |e, window, cx| e.start_draft(None, window, cx)));
    editor.update_in(vcx, |e, window, cx| {
        e.set_draft(ExternalSystem::Jira, "STALE-1", "Stale", "", window, cx);
    });
    let concurrent = ref_item(ExternalSystem::Jira, "NEW-1", "Concurrent", "", None);
    assert!(wb.update(vcx, |w, cx| {
        w.apply_edit(
            &Edit::SetExternalRefs {
                target: ElementRef::Condition(deep),
                refs: vec![concurrent.clone()],
            },
            cx,
        )
    }));
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(!editor.update(vcx, |e, cx| e.apply_draft(cx)));
    vcx.read_entity(&editor, |e, _| {
        assert!(e.has_draft());
        assert!(e.draft_error().is_some());
    });
    vcx.read_entity(&wb, |w, _| {
        assert_eq!(
            w.workspace()
                .project()
                .external_refs(ElementRef::Condition(deep)),
            std::slice::from_ref(&concurrent)
        );
    });

    // Deleted owner guard: when the drafted owner disappears, the draft and selection clear.
    editor.update(vcx, |e, cx| e.select_owner(ElementRef::Party(party), cx));
    assert!(editor.update_in(vcx, |e, window, cx| e.start_draft(None, window, cx)));
    editor.update_in(vcx, |e, window, cx| {
        e.set_draft(ExternalSystem::Jira, "ORPHAN-1", "Orphan", "", window, cx);
    });
    let replacement = Project::new(m);
    wb.update_in(vcx, |w, window, cx| {
        w.show_project(replacement, "After delete", None, window, cx);
    });
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    vcx.read_entity(&editor, |e, _| {
        assert_eq!(e.selected(), None);
        assert!(!e.has_draft());
    });
    assert!(!editor.update(vcx, |e, cx| e.apply_draft(cx)));
}
