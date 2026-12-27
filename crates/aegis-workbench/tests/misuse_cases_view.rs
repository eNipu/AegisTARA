#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::{rc::Rc, sync::Arc};

use aegis_client::commands::Edit;
use aegis_client::explorer::{ExplorerKey, Folder, Owner};
use aegis_client::grid::{CellInput, GridSelection};
use aegis_client::i18n::{Catalog, Language};
use aegis_client::settings::Appearance;
use aegis_client::view::{Selection, TableId};
use aegis_model::{
    AssetId, AttrValue, ElementId, ElementKind, LinkTarget, Methodology, MethodologyDef, Project,
    ThreatId,
};
use aegis_workbench::app::{TableTab, Workbench, apply_appearance, bind_all};
use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext};

const CASES: ExplorerKey = ExplorerKey::Folder(Owner::Project, Folder::MisuseCases);
const THREATS: ExplorerKey = ExplorerKey::Folder(Owner::Project, Folder::Threats);
const DESCRIPTION: &str = "Forward the unlock challenge.";

fn fixture(hidden: bool) -> (Project, ElementId, ThreatId) {
    let mut def =
        MethodologyDef::read_pack(Methodology::iso21434_r155_pack().as_bytes()).expect("pack");
    def.hide_misuse_cases = hidden;
    let mut project = Project::new(Arc::new(Methodology::new(def).expect("methodology")));
    let (case, asset, threat) = (ElementId::new_v7(), AssetId::new_v7(), ThreatId::new_v7());
    let all_props: Vec<usize> = (0..project.methodology().properties().count()).collect();
    for edit in [
        Edit::AddAsset {
            id: asset,
            name: "Receiver".into(),
            properties: all_props,
        },
        Edit::AddThreat {
            id: threat,
            name: "Spoof unlock".into(),
            asset,
            category: 0,
        },
        Edit::AddMisuseCase {
            id: case,
            name: "Relay the fob".into(),
        },
        Edit::SetMisuseCaseDescription {
            id: case,
            text: DESCRIPTION.into(),
        },
        Edit::SetMisuseCaseThreatLink {
            id: case,
            threat,
            linked: true,
        },
    ] {
        for op in edit.to_ops(&project, "tester", 1).expect("seed edit") {
            project.apply(op).expect("apply seed");
        }
    }
    (project, case, threat)
}

fn workbench(
    project: Project,
    cx: &mut TestAppContext,
) -> (Entity<Workbench>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        bind_all(cx);
    });
    let (wb, vcx) = cx.add_window_view(|window, cx| {
        apply_appearance(Appearance::Light, window, cx);
        Workbench::new(
            Rc::new(Catalog::load(Language::En)),
            Appearance::Light,
            None,
            window,
            cx,
        )
    });
    wb.update_in(vcx, |w, window, cx| {
        w.show_project(project, "Test project", None, window, cx)
    });
    (wb, vcx)
}

fn column(tab: &TableTab, key: &str) -> usize {
    tab.visible_columns()
        .iter()
        .position(|c| c.key == key)
        .expect("column")
}

#[gpui::test]
fn opens_one_misuse_grid_and_supports_undoable_edits(cx: &mut TestAppContext) {
    let (project, case, threat) = fixture(false);
    let (wb, vcx) = workbench(project, cx);
    let run =
        |id, vcx: &mut VisualTestContext| wb.update_in(vcx, |w, window, cx| w.run(id, window, cx));
    wb.update_in(vcx, |w, window, cx| w.open(CASES, window, cx));
    let tab = vcx
        .read_entity(&wb, |w, _| w.table_tab(CASES))
        .expect("folder opens grid");

    run("close-tab", vcx);
    assert!(!vcx.read_entity(&wb, |w, cx| w.has_tab(CASES, cx)));
    run("show-misuse-cases", vcx);
    assert!(vcx.read_entity(&wb, |w, cx| w.has_tab(CASES, cx)));

    let target = Selection::MisuseCase(case);
    let child = ExplorerKey::Element(Owner::Project, Folder::MisuseCases, target);
    let assert_focused = |vcx: &mut VisualTestContext| {
        vcx.read_entity(&wb, |w, cx| {
            assert_eq!(
                w.table_tab(CASES).expect("project grid").entity_id(),
                tab.entity_id()
            );
            assert!(w.has_tab(CASES, cx));
            let t = tab.read(cx);
            let row = t.selection().expect("focused row").active_row;
            assert_eq!(t.displayed_row(row).and_then(|r| r.target), Some(target));
        });
    };
    wb.update_in(vcx, |w, window, cx| w.open(child, window, cx));
    assert_focused(vcx);
    tab.update(vcx, |t, cx| t.set_selection(None, cx));
    wb.update_in(vcx, |w, window, cx| w.open_target(target, window, cx));
    assert_focused(vcx);

    run("grid-add-row", vcx);
    let added = vcx.read_entity(&tab, |t, _| {
        let row = t.selection().expect("added row selected").active_row;
        let Some(Selection::MisuseCase(id)) = t.displayed_row(row).and_then(|r| r.target) else {
            panic!("expected added misuse case");
        };
        assert_ne!(id, case);
        id
    });
    tab.update_in(vcx, |t, window, cx| t.cancel_edit(window, cx));
    vcx.read_entity(&wb, |w, _| {
        assert!(w.workspace().project().element(added).is_some())
    });
    run("undo", vcx);
    vcx.read_entity(&wb, |w, _| {
        assert!(w.workspace().project().element(added).is_none())
    });

    let description = |vcx: &mut VisualTestContext| {
        vcx.read_entity(&wb, |w, _| {
            w.workspace()
                .project()
                .element(case)
                .expect("case")
                .attribute("description")
                .cloned()
        })
    };
    let edit_description = |text: &str, vcx: &mut VisualTestContext| {
        tab.update_in(vcx, |t, window, cx| {
            t.set_selection(Some(GridSelection::single(0, column(t, "description"))), cx);
            t.commit_input(CellInput::Text(text.into()), window, cx)
        })
    };
    assert!(edit_description("Updated description", vcx));
    assert_eq!(
        description(vcx),
        Some(AttrValue::Text("Updated description".into()))
    );
    assert!(edit_description("", vcx));
    assert_eq!(description(vcx), None);
    run("undo", vcx);
    assert_eq!(
        description(vcx),
        Some(AttrValue::Text("Updated description".into()))
    );
    run("undo", vcx);
    assert_eq!(description(vcx), Some(AttrValue::Text(DESCRIPTION.into())));

    run("grid-delete-rows", vcx);
    vcx.read_entity(&wb, |w, _| {
        assert!(w.workspace().project().element(case).is_none())
    });
    run("undo", vcx);
    assert_eq!(description(vcx), Some(AttrValue::Text(DESCRIPTION.into())));

    wb.update(vcx, |w, cx| w.set_read_only(Some("Read-only".into()), cx));
    assert!(!edit_description("Blocked", vcx));
    assert!(!tab.update_in(vcx, |t, window, cx| t.start_edit(window, cx)));
    run("grid-add-row", vcx);
    run("grid-delete-rows", vcx);
    vcx.read_entity(&wb, |w, _| {
        let p = w.workspace().project();
        assert_eq!(p.element_count(ElementKind::MisuseCase), 1);
        assert_eq!(
            p.element(case).expect("case").links(),
            &[LinkTarget::Threat(threat)]
        );
    });
    assert_eq!(description(vcx), Some(AttrValue::Text(DESCRIPTION.into())));
}

#[gpui::test]
fn hidden_grid_cannot_open_and_threat_picker_edits_existing_link(cx: &mut TestAppContext) {
    let (project, case, threat) = fixture(true);
    let (wb, vcx) = workbench(project, cx);
    let target = Selection::MisuseCase(case);
    let child = ExplorerKey::Element(Owner::Project, Folder::MisuseCases, target);
    wb.update_in(vcx, |w, window, cx| w.open(THREATS, window, cx));
    wb.update_in(vcx, |w, window, cx| {
        let selected = w.state().selected;
        let groups = w.center_group_count(cx);
        w.open(CASES, window, cx);
        w.open(child, window, cx);
        w.open_beside(CASES, window, cx);
        w.run("show-misuse-cases", window, cx);
        w.open_target(target, window, cx);
        assert_eq!(w.state().selected, selected);
        assert_eq!(w.center_group_count(cx), groups);
        assert!(!w.has_tab(CASES, cx));
        assert!(w.table_tab(CASES).is_none());
        let element = w.workspace().project().element(case).expect("hidden case");
        assert_eq!(element.name(), "Relay the fob");
        assert_eq!(
            element.attribute("description"),
            Some(&AttrValue::Text(DESCRIPTION.into()))
        );
        assert_eq!(element.links(), &[LinkTarget::Threat(threat)]);
    });
    let tab = vcx
        .read_entity(&wb, |w, _| w.table_tab(THREATS))
        .expect("threats grid");
    tab.update_in(vcx, |t, window, cx| {
        let row = t.displayed_row(0).expect("threat row");
        assert_eq!(row.target, Some(Selection::Threat(threat)));
        let col = TableId::Threats
            .columns()
            .iter()
            .position(|c| c.key == "misuse-cases")
            .expect("chip column");
        let chip = &row.cells[col].chips[0];
        assert_eq!(chip.target, target);
        assert_eq!(chip.visual_id, "MU00");
        assert_eq!(chip.label, "Relay the fob");
        t.set_selection(
            Some(GridSelection::single(0, column(t, "misuse-cases"))),
            cx,
        );
        assert!(t.start_edit(window, cx));
    });
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    let picker = vcx
        .read_entity(&tab, |t, _| t.active_link_picker().cloned())
        .expect("link picker");
    vcx.read_entity(&picker, |p, _| {
        assert!(p.picker().active().expect("option").linked)
    });
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    vcx.read_entity(&picker, |p, _| {
        assert!(!p.picker().active().expect("option").linked)
    });
    vcx.read_entity(&wb, |w, cx| {
        assert!(!w.has_tab(CASES, cx));
        let element = w.workspace().project().element(case).expect("hidden case");
        assert!(element.links().is_empty());
        assert_eq!(
            element.attribute("description"),
            Some(&AttrValue::Text(DESCRIPTION.into()))
        );
    });
}

#[gpui::test]
fn opening_a_rationale_cell_keeps_its_lines(cx: &mut TestAppContext) {
    let (project, _, threat) = fixture(false);
    let (wb, vcx) = workbench(project, cx);
    let text = "First line.\nSecond line.";
    wb.update_in(vcx, |w, window, cx| {
        let text = text.into();
        assert!(w.apply_edit(&Edit::SetFeasibilityRationale { threat, text }, cx));
        w.open(THREATS, window, cx);
    });
    let tab = vcx
        .read_entity(&wb, |w, _| w.table_tab(THREATS))
        .expect("grid");
    tab.update_in(vcx, |t, window, cx| {
        t.toggle_column("rationale", cx);
        let col = column(t, "rationale");
        t.set_selection(Some(GridSelection::single(0, col)), cx);
        assert!(!t.start_edit(window, cx), "one line cannot hold this text");
    });
    let note = vcx.read_entity(&wb, |w, _| w.note().unwrap_or_default().to_string());
    assert_eq!(
        note,
        "This text has several lines. Edit it in the inspector."
    );
    tab.update_in(vcx, |t, window, cx| {
        assert!(t.commit_input(CellInput::Text("One line.".into()), window, cx));
        assert!(t.start_edit(window, cx));
    });
    wb.update_in(vcx, |w, window, cx| w.run("undo", window, cx));
    vcx.read_entity(&wb, |w, _| {
        let p = w.workspace().project();
        let at = p.threat_scenario_idx(&threat).expect("threat");
        let threat = p.threat_scenario(at).expect("threat");
        assert_eq!(threat.feasibility_rationale(), text);
    });
}
