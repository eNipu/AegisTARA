//! The security test import tab in the workbench (ADR 0080): a tester's
//! file opens with what each finding would do, the user picks findings and
//! what they are about, and Import adds them as one undo step. A bad file
//! or a read-only project leaves a note and changes nothing.
#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::rc::Rc;

use aegis_client::demo::demo_workspace;
use aegis_client::findings::{Change, choices};
use aegis_client::i18n::{Catalog, Language};
use aegis_client::settings::Appearance;
use aegis_model::ElementKind;
use aegis_workbench::app::{FindingsTab, Workbench, apply_appearance, bind_all};
use gpui::{AppContext as _, Entity, Modifiers, TestAppContext, VisualTestContext};

fn sample(name: &str) -> Vec<u8> {
    let dir = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/manual/samples/findings"
    );
    std::fs::read(format!("{dir}/{name}")).expect("the sample file")
}

/// A workbench showing the demo project.
fn demo(cx: &mut TestAppContext) -> (Entity<Workbench>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        bind_all(cx);
    });
    let catalog = Rc::new(Catalog::load(Language::En));
    let (wb, vcx) = cx.add_window_view(|window, cx| {
        apply_appearance(Appearance::Light, window, cx);
        Workbench::new(catalog, Appearance::Light, None, window, cx)
    });
    show_demo(&wb, vcx);
    (wb, vcx)
}

fn show_demo(wb: &Entity<Workbench>, vcx: &mut VisualTestContext) {
    vcx.update(|window, cx| {
        wb.update(cx, |w, cx| {
            let project = demo_workspace(Language::En).project().clone();
            w.show_project(project, "Demo", None, window, cx);
        });
    });
    vcx.run_until_parked();
}

fn open(wb: &Entity<Workbench>, vcx: &mut VisualTestContext, name: &str, bytes: &[u8]) -> bool {
    let ok =
        vcx.update(|window, cx| wb.update(cx, |w, cx| w.open_findings(name, bytes, window, cx)));
    vcx.run_until_parked();
    ok
}

fn tab(wb: &Entity<Workbench>, vcx: &mut VisualTestContext) -> Option<Entity<FindingsTab>> {
    vcx.read_entity(wb, |w, _| w.findings_tab().cloned())
}

fn records(wb: &Entity<Workbench>, vcx: &mut VisualTestContext) -> usize {
    vcx.read_entity(wb, |w, _| {
        let p = w.workspace().project();
        p.elements(ElementKind::Verification).count()
    })
}

fn run(wb: &Entity<Workbench>, vcx: &mut VisualTestContext, id: &str) {
    vcx.update(|window, cx| wb.update(cx, |w, cx| w.run(id, window, cx)));
    vcx.run_until_parked();
}

fn note(wb: &Entity<Workbench>, vcx: &mut VisualTestContext) -> String {
    vcx.read_entity(wb, |w, _| w.note().unwrap_or_default().to_owned())
}

fn click(vcx: &mut VisualTestContext, selector: &'static str) {
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    let place = vcx.debug_bounds(selector).expect(selector);
    vcx.simulate_click(place.center(), Modifiers::default());
    vcx.run_until_parked();
}

#[gpui::test]
fn a_report_is_imported_as_one_undo_step_and_the_retest_updates_it(cx: &mut TestAppContext) {
    let (wb, vcx) = demo(cx);
    let before = records(&wb, vcx);
    assert!(open(&wb, vcx, "report.csv", &sample("report-en.csv")));
    click(vcx, "findings-apply");
    assert_eq!(records(&wb, vcx), before + 3);
    assert!(tab(&wb, vcx).is_none(), "the tab closes when all is in");
    assert!(note(&wb, vcx).contains("report.csv"));

    run(&wb, vcx, "undo");
    assert_eq!(records(&wb, vcx), before);
    run(&wb, vcx, "redo");
    assert_eq!(records(&wb, vcx), before + 3);

    assert!(open(&wb, vcx, "retest.csv", &sample("retest-en.csv")));
    let retest = tab(&wb, vcx).expect("the tab");
    let updates = vcx.read_entity(&retest, |t, _| {
        let changed = |c: &Change| matches!(c, Change::Update { .. });
        t.screen()
            .rows()
            .filter(|(_, r)| changed(&r.change))
            .count()
    });
    assert!(updates > 0, "the retest names findings of the report");
    click(vcx, "findings-apply");
    assert_eq!(
        records(&wb, vcx),
        before + 3,
        "a retest adds no second record"
    );
}

#[gpui::test]
fn a_finding_opens_and_takes_a_target(cx: &mut TestAppContext) {
    let (wb, vcx) = demo(cx);
    assert!(open(&wb, vcx, "report.csv", &sample("report-en.csv")));
    let tab = tab(&wb, vcx).expect("the tab");
    // MM-03 names nothing of the project.
    assert_eq!(vcx.read_entity(&tab, |t, _| t.screen().unlinked()), 1);
    click(vcx, "findings-row-2");
    assert_eq!(vcx.read_entity(&tab, |t, _| t.opened()), Some(2));
    click(vcx, "findings-target-0");
    let first = vcx.read_entity(&wb, |w, _| choices(w.workspace().project())[0]);
    let targets = |vcx: &mut VisualTestContext| {
        vcx.read_entity(&tab, |t, _| {
            let (_, row) = t.screen().rows().nth(2).expect("MM-03");
            row.targets.clone()
        })
    };
    assert_eq!(targets(vcx).into_iter().collect::<Vec<_>>(), [first]);
    assert_eq!(vcx.read_entity(&tab, |t, _| t.screen().unlinked()), 0);
    click(vcx, "findings-target-0");
    assert!(targets(vcx).is_empty());

    // Leaving findings out leaves them out of the project.
    let before = records(&wb, vcx);
    for ix in [0, 1] {
        tab.update(vcx, |t, cx| t.set_taken(ix, false, cx));
    }
    click(vcx, "findings-apply");
    assert_eq!(records(&wb, vcx), before + 1);
}

#[gpui::test]
fn a_bad_file_leaves_a_note_and_no_tab(cx: &mut TestAppContext) {
    let (wb, vcx) = demo(cx);
    for bytes in [&b"nope"[..], b"", b"\xff\xfe\x00"] {
        assert!(!open(&wb, vcx, "bad.csv", bytes));
        let note = note(&wb, vcx);
        assert!(note.contains("bad.csv"), "{note:?}");
        assert!(tab(&wb, vcx).is_none());
    }
}

#[gpui::test]
fn a_read_only_project_refuses_the_import(cx: &mut TestAppContext) {
    let (wb, vcx) = demo(cx);
    let before = records(&wb, vcx);
    assert!(open(&wb, vcx, "report.csv", &sample("report-en.csv")));
    vcx.update(|_, cx| {
        wb.update(cx, |w, cx| {
            w.set_read_only(Some("Locked for test".into()), cx);
        });
    });
    click(vcx, "findings-apply");
    assert_eq!(records(&wb, vcx), before);
    assert_eq!(note(&wb, vcx), "Locked for test");
    assert!(tab(&wb, vcx).is_some(), "the choices are kept");
}

#[gpui::test]
fn close_tab_and_another_project_close_the_import(cx: &mut TestAppContext) {
    let (wb, vcx) = demo(cx);
    let report = sample("report-en.csv");
    assert!(open(&wb, vcx, "report.csv", &report));
    run(&wb, vcx, "close-tab");
    assert!(tab(&wb, vcx).is_none());
    assert!(open(&wb, vcx, "report.csv", &report));
    click(vcx, "findings-close");
    assert!(tab(&wb, vcx).is_none());
    assert!(open(&wb, vcx, "report.csv", &report));
    show_demo(&wb, vcx);
    assert!(tab(&wb, vcx).is_none());
}
