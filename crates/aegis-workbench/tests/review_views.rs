#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use aegis_client::commands::Edit;
use aegis_client::explorer::{ExplorerKey, Folder, Owner};
use aegis_client::folder::WorkspaceFolder;
use aegis_client::grid::GridSelection;
use aegis_client::i18n::{Catalog, Language};
use aegis_client::license_file::LocalLicense;
use aegis_client::report::doc::{Block, Style};
use aegis_client::report::{ExportKind, ReportOptions};
use aegis_client::review::{ReviewAction, ReviewChange};
use aegis_client::settings::Appearance;
use aegis_client::view::Selection;
use aegis_model::{
    AssetId, ClaimId, ComponentId, ControlId, DamageId, ElementId, ElementRef, GoalId, Methodology,
    NodeId, Project, ReviewTarget, SharedStepId, ThreatId, TreeId,
};
use aegis_workbench::app::{Workbench, apply_appearance, bind_all};
use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext};

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("aegis-review-view-{}", NodeId::new_v7())))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[gpui::test]
fn saved_reviews_are_copied_and_corruption_stays_visible(cx: &mut TestAppContext) {
    let source = Scratch::new();
    let copy = Scratch::new();
    let refused = Scratch::new();
    let project = Project::new(Arc::new(Methodology::iso21434_r155().expect("methodology")));
    let target = ElementRef::ItemDescription;
    let folder = WorkspaceFolder::create(&source.0, &project).expect("create project");
    let mut record = folder.load_reviews().expect("empty record");
    folder
        .append_review(
            &project,
            &mut record,
            ReviewAction::Start {
                target: ReviewTarget::Element(target),
                text: "Check scope".into(),
            },
            "Test",
            0,
            0,
        )
        .expect("seed note");
    let note = record.threads()[0].notes[0].entry_id.clone();
    drop(folder);
    cx.update(|cx| {
        gpui_component::init(cx);
        bind_all(cx);
    });
    let catalog = Rc::new(Catalog::load(Language::En));
    let (view, cx) = cx.add_window_view(|window, cx| {
        apply_appearance(Appearance::Light, window, cx);
        Workbench::new(catalog, Appearance::Light, None, window, cx)
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    view.update_in(cx, |w, window, cx| {
        w.open_folder(&source.0, window, cx).expect("open source");
        let opened = &w.review_threads().expect("opened notes")[0].notes[0];
        assert_eq!(opened.entry_id, note);
        assert_eq!(opened.text, "Check scope");
        assert!(!w.can_add_review());
        w.set_license(Some(LocalLicense {
            customer: "Test".into(),
            editing: true,
            grace: false,
            days_left: Some(5),
            community: false,
        }));
        let id = w
            .append_review(
                ReviewAction::Reply {
                    thread_id: note.clone(),
                    text: "Follow-up".into(),
                },
                cx,
            )
            .expect("append");
        assert_eq!(w.review_write_result(id), Some(&Ok(())));
        assert_eq!(w.review_change(&note), ReviewChange::Unchanged);
        assert!(w.apply_edit(
            &Edit::SetDescription {
                target,
                text: "Updated".into()
            },
            cx
        ));
        assert_eq!(w.review_change(&note), ReviewChange::Unknown);
        assert!(!w.can_add_review());
        w.save(cx).expect("save");
        assert_eq!(w.review_change(&note), ReviewChange::Changed);

        w.save_as(&copy.0, window, cx).expect("copy");
        assert_eq!(w.review_change(&note), ReviewChange::Changed);
        assert_eq!(
            w.review_threads().expect("copied notes")[0].notes[0].text,
            "Check scope"
        );
        assert_eq!(w.review_write_result(id), None);
        let side_record = source.0.join("reviews/notes.json");
        assert_eq!(
            fs::read(&side_record).expect("source notes"),
            fs::read(copy.0.join("reviews/notes.json")).expect("copy notes")
        );
        let copy_record = copy.0.join("reviews/notes.json");
        let prior = fs::read(&copy_record).expect("copy notes before failure");
        // Occupy the private writer's candidate names while leaving the
        // checked notes.json file readable.
        let pid = std::process::id();
        for seq in 0..1024 {
            fs::write(
                copy.0.join(format!("reviews/.notes.json.{pid}.{seq}.tmp")),
                [],
            )
            .expect("occupy temporary file name");
        }
        let error = w
            .append_review(
                ReviewAction::Start {
                    target: ReviewTarget::Element(target),
                    text: "Cannot write".into(),
                },
                cx,
            )
            .expect_err("temporary file allocation must fail");
        assert!(
            error.contains("could not allocate a unique temporary file"),
            "{error}"
        );
        let threads = w.review_threads().expect("prior record");
        assert_eq!(threads.len(), 1);
        assert_eq!(threads[0].notes.len(), 2);
        assert_eq!(threads[0].notes[0].entry_id, note);
        assert_eq!(threads[0].notes[1].text, "Follow-up");
        assert_eq!(fs::read(copy_record).expect("unchanged record"), prior);
        assert_eq!(w.folder(), Some(copy.0.as_path()));
        fs::write(side_record, "corrupt").expect("corrupt source record");
        w.open_folder(&source.0, window, cx)
            .expect("open project with corrupt reviews");
        assert!(w.review_threads().is_err());
        assert!(!w.can_add_review());
        let error = w
            .save_as(&refused.0, window, cx)
            .expect_err("invalid record prevents copy");
        assert_eq!(w.note(), Some(error.as_str()));
        assert_eq!(w.folder(), Some(source.0.as_path()));
        assert!(!refused.0.exists());
    });
}

fn project_with(edits: impl IntoIterator<Item = Edit>) -> Project {
    let mut project = Project::new(Arc::new(Methodology::iso21434_r155().expect("methodology")));
    for edit in edits {
        for op in edit.to_ops(&project, "Test", 1).expect("fixture edit") {
            project.apply(op).expect("fixture operation");
        }
    }
    project
}

fn review_fixture(source: &Scratch) -> (ComponentId, ElementId) {
    let included = ElementId::new_v7();
    let excluded = ElementId::new_v7();
    let live = ComponentId::new_v7();
    let elsewhere = ComponentId::new_v7();
    let orphan = ComponentId::new_v7();
    let project = project_with([
        Edit::AddSystem {
            id: included,
            name: "Included system".into(),
        },
        Edit::AddSystem {
            id: excluded,
            name: "Other system".into(),
        },
        Edit::AddSystemComponent {
            id: live,
            name: "Live controller".into(),
            system: Some(included),
        },
        Edit::AddSystemComponent {
            id: elsewhere,
            name: "Other controller".into(),
            system: Some(excluded),
        },
        Edit::AddSystemComponent {
            id: orphan,
            name: "Removed controller".into(),
            system: None,
        },
    ]);
    let mut saved = project.clone();
    for op in (Edit::RemoveComponent { component: orphan })
        .to_ops(&saved, "Analyst", 2)
        .expect("remove fixture component")
    {
        saved.apply(op).expect("apply removal");
    }
    let folder = WorkspaceFolder::create(&source.0, &saved).expect("write fixture project");
    let mut record = folder.load_reviews().expect("empty record");
    for (target, author, text) in [
        (
            ElementRef::Component(live),
            "Alice",
            "Check split power feed",
        ),
        (
            ElementRef::Component(live),
            "Brenda",
            "Obsolete firmware question",
        ),
        (
            ElementRef::Component(elsewhere),
            "Carol",
            "Check external harness",
        ),
        (
            ElementRef::Component(orphan),
            "Deb",
            "Check retired controller",
        ),
        (
            ElementRef::ItemDescription,
            "Emma",
            "Earlier item description question",
        ),
    ] {
        folder
            .append_review(
                &project,
                &mut record,
                ReviewAction::Start {
                    target: ReviewTarget::Element(target),
                    text: text.into(),
                },
                author,
                1,
                0,
            )
            .expect("author fixture note");
        if matches!(author, "Brenda" | "Emma") {
            let thread_id = record.threads().last().expect("new thread").notes[0]
                .thread_id
                .clone();
            folder
                .append_review(
                    &project,
                    &mut record,
                    ReviewAction::Resolve { thread_id },
                    author,
                    2,
                    0,
                )
                .expect("resolve fixture note");
        }
    }
    (live, included)
}

#[gpui::test]
fn reviews_tab_dispatches_navigates_and_resets(cx: &mut TestAppContext) {
    let source = Scratch::new();
    let (live, system) = review_fixture(&source);
    let (wb, cx) = opened(cx, &source);
    wb.update_in(cx, |w, window, cx| w.run("focus-explorer", window, cx));
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        window.dispatch_action(
            aegis_workbench::app::dispatch_id("show-reviews").expect("registered Reviews action"),
            cx,
        );
    });
    cx.run_until_parked();
    let tab = cx.read_entity(&wb, |w, _| w.reviews_tab().expect("Reviews open").clone());
    wb.update_in(cx, |w, window, cx| {
        enable_reviews(w);
        w.run("show-reviews", window, cx);
        assert_eq!(
            w.reviews_tab().map(Entity::entity_id),
            Some(tab.entity_id())
        );
    });
    let (live_row, orphan_row, resolved_row, target) = cx.read_entity(&tab, |t, _| {
        let rows = t.open_items();
        assert_eq!(
            rows.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(),
            [
                "Check split power feed",
                "Check external harness",
                "Check retired controller"
            ]
        );
        assert!(rows[0].label.contains("Live controller"));
        assert_eq!(rows[0].navigate, Some(Selection::Component(live)));
        assert_eq!(rows[2].navigate, None);
        assert_eq!(rows[2].label, "Element no longer in the project");
        assert!(!t.show_resolved());
        assert_eq!(t.resolved_fallback().len(), 1);
        let resolved = &t.resolved_fallback()[0];
        assert_eq!(resolved.text, "Earlier item description question");
        let choice = t
            .picker_targets()
            .iter()
            .find(|c| c.target == ReviewTarget::Element(ElementRef::Element(system)))
            .expect("generic system target");
        // The list is searched by ID or name and stays short.
        let (all, more) = t.matching_targets("");
        assert!(all.len() <= 8);
        assert_eq!(all.len() + more, t.picker_targets().len());
        let (found, _) = t.matching_targets(&choice.label.to_uppercase());
        assert!(found.contains(&choice));
        assert_eq!(t.matching_targets("no such name"), (Vec::new(), 0));
        (
            rows[0].clone(),
            rows[2].clone(),
            resolved.clone(),
            choice.target,
        )
    });
    tab.update_in(cx, |t, window, cx| t.activate_item(&live_row, window, cx));
    cx.read_entity(&wb, |w, cx| {
        assert_eq!(
            w.inspector().read(cx).selection(),
            Some(Selection::Component(live))
        );
    });
    tab.update_in(cx, |t, window, cx| {
        t.activate_item(&orphan_row, window, cx);
        assert_eq!(
            t.inline_thread()
                .expect("orphan discussion")
                .read(cx)
                .thread_id(),
            Some(orphan_row.thread_id.as_str())
        );
        t.set_show_resolved(true, cx);
        t.activate_item(&resolved_row, window, cx);
        assert_eq!(
            t.inline_thread()
                .expect("resolved discussion")
                .read(cx)
                .thread_id(),
            Some(resolved_row.thread_id.as_str())
        );
        t.open_picker_target(target, cx);
    });
    let body = cx.read_entity(&tab, |t, _| {
        t.inline_thread().expect("picker discussion").clone()
    });
    body.update_in(cx, |body, window, cx| {
        body.compose(None, window, cx);
        body.draft().expect("composer").update(cx, |input, cx| {
            input.set_value(String::from("Check system boundaries"), window, cx);
        });
        body.submit(cx);
    });
    cx.run_until_parked();
    cx.read_entity(&tab, |t, _| {
        let last = t.open_items().last().expect("new thread in queue");
        assert_eq!(last.text, "Check system boundaries");
        assert_eq!(last.target, Some(target));
    });
    let other = Scratch::new();
    WorkspaceFolder::create(&other.0, &project_with([])).expect("second project");
    wb.update_in(cx, |w, window, cx| {
        w.open_folder(&other.0, window, cx).expect("switch project");
        assert!(w.reviews_tab().is_none());
        w.run("show-reviews", window, cx);
        let replacement = w.reviews_tab().expect("new Reviews tab");
        assert_ne!(replacement.entity_id(), tab.entity_id());
        assert!(replacement.read(cx).open_items().is_empty());
        assert!(!replacement.read(cx).show_resolved());
    });
}

#[gpui::test]
fn reports_include_only_scoped_open_notes_and_refuse_invalid_records(cx: &mut TestAppContext) {
    let source = Scratch::new();
    review_fixture(&source);
    let (wb, cx) = opened(cx, &source);
    wb.update_in(cx, |w, window, cx| w.run("show-reports", window, cx));
    let tab = cx.read_entity(&wb, |w, _| w.reports_tab().expect("Reports open").clone());
    let heading = "Open review notes";
    let section_rows = |cx: &mut VisualTestContext| {
        cx.read_entity(&tab, |t, _| {
            t.preview()
                .sections
                .iter()
                .find(|s| s.title == heading)
                .map(|s| s.rows)
        })
    };
    assert!(!cx.read_entity(&tab, |t, _| t.profile().review_notes));
    assert_eq!(section_rows(cx), None);
    tab.update(cx, |t, cx| {
        t.toggle_system("Included system", cx);
        t.set_review_notes(true, cx);
    });
    assert_eq!(section_rows(cx), Some(1));
    let options = |cx: &mut VisualTestContext| ReportOptions {
        profile: cx.read_entity(&tab, |t, _| t.profile().clone()),
        ..ReportOptions::default()
    };
    let path = source.0.join("report.html");
    let export = |cx: &mut VisualTestContext, opts: &ReportOptions| {
        cx.read_entity(&wb, |w, _| {
            w.export_report_to_path(ExportKind::Report, opts, &path)
        })
    };
    let scoped = options(cx);
    assert!(scoped.profile.review.is_empty());
    export(cx, &scoped).expect("export scoped notes");
    let report = fs::read_to_string(&path).expect("read report");
    assert!(report.contains("Check split power feed"));
    for omitted in [
        "Obsolete firmware question",
        "Check external harness",
        "Check retired controller",
        "Earlier item description question",
    ] {
        assert!(!report.contains(omitted), "{omitted}");
    }
    fs::remove_file(&path).expect("remove successful export");
    fs::write(source.0.join("reviews/notes.json"), "corrupt").expect("corrupt review record");
    assert!(export(cx, &scoped).is_err());
    assert!(!path.exists());
    wb.update(cx, Workbench::refresh_reviews);
    cx.run_until_parked();
    cx.read_entity(&tab, |t, _| {
        assert!(
            t.preview()
                .title
                .contains(&Catalog::load(Language::En).tr("review-read-error"))
        );
        assert!(t.preview().sections.is_empty());
    });
    tab.update(cx, |t, cx| t.set_review_notes(false, cx));
    assert_eq!(section_rows(cx), None);
    let disabled = options(cx);
    export(cx, &disabled).expect("export without review notes");
    let report = fs::read_to_string(&path).expect("read report without notes");
    assert!(!report.contains(heading));
    assert!(!report.contains("Check split power feed"));
}

#[gpui::test]
fn summary_tab_shows_open_local_review_notes_and_read_errors(cx: &mut TestAppContext) {
    let source = Scratch::new();
    review_fixture(&source);
    let (wb, cx) = opened(cx, &source);
    wb.update_in(cx, |w, window, cx| w.run("show-summary", window, cx));
    let tab = cx.read_entity(&wb, |w, _| w.summary_tab().expect("Summary open").clone());
    let notes = |cx: &mut VisualTestContext| {
        cx.read_entity(&tab, |t, _| {
            let pair = t
                .blocks()
                .windows(2)
                .find(|pair| matches!(&pair[0], Block::Heading(3, title) if title == "Open review notes"))
                .expect("review heading");
            let Block::Table { rows, .. } = &pair[1] else {
                panic!("expected a review table");
            };
            rows.iter().flatten().cloned().collect::<Vec<_>>()
        })
    };
    let open = "Check split power feed";
    let cells = notes(cx);
    assert!(cells.iter().any(|cell| cell == open));
    assert!(
        !cells
            .iter()
            .any(|cell| cell == "Obsolete firmware question")
    );
    wb.update(cx, |w, cx| {
        enable_reviews(w);
        let thread_id = w
            .review_threads()
            .expect("local review threads")
            .iter()
            .filter_map(|thread| thread.notes.first())
            .find(|note| note.text == open)
            .expect("open note")
            .thread_id
            .clone();
        w.append_review(ReviewAction::Resolve { thread_id }, cx)
            .expect("resolve note");
    });
    assert!(!notes(cx).iter().any(|cell| cell == open));

    fs::write(source.0.join("reviews/notes.json"), "corrupt").expect("corrupt review record");
    wb.update(cx, Workbench::refresh_reviews);
    cx.read_entity(&tab, |t, _| {
        let error = Catalog::load(Language::En).tr("review-read-error");
        assert!(matches!(
            t.blocks().last(),
            Some(Block::Paragraph(text, Style::Muted)) if text.starts_with(&error)
        ));
    });
}

fn opened<'a>(
    cx: &'a mut TestAppContext,
    source: &Scratch,
) -> (Entity<Workbench>, &'a mut VisualTestContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        bind_all(cx);
    });
    let (wb, cx) = cx.add_window_view(|window, cx| {
        apply_appearance(Appearance::Light, window, cx);
        Workbench::new(
            Rc::new(Catalog::load(Language::En)),
            Appearance::Light,
            None,
            window,
            cx,
        )
    });
    wb.update_in(cx, |w, window, cx| {
        w.open_folder(&source.0, window, cx).expect("open fixture")
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    (wb, cx)
}

fn enable_reviews(w: &mut Workbench) {
    w.set_license(Some(LocalLicense {
        customer: "Test".into(),
        editing: true,
        grace: false,
        days_left: Some(5),
        community: false,
    }));
}

#[gpui::test]
fn inspector_retains_failed_draft_and_tracks_selected_target(cx: &mut TestAppContext) {
    let source = Scratch::new();
    let asset = AssetId::new_v7();
    let other = AssetId::new_v7();
    let project = project_with([asset, other].map(|id| Edit::AddAsset {
        id,
        name: "Controller".into(),
        properties: vec![0],
    }));
    WorkspaceFolder::create(&source.0, &project).expect("create fixture");
    let (wb, cx) = opened(cx, &source);
    let inspector = wb.update(cx, |w, cx| {
        w.select_element(Some(Selection::Asset(asset)), cx);
        w.inspector().clone()
    });
    let body = cx.read_entity(&inspector, |i, _| {
        i.review_thread().expect("discussion").clone()
    });
    body.update_in(cx, |body, window, cx| {
        assert_eq!(
            body.target(),
            Some(ReviewTarget::Element(ElementRef::Asset(asset)))
        );
        body.compose(None, window, cx);
        body.draft().expect("draft").update(cx, |input, cx| {
            input.set_value(String::from("Check ownership"), window, cx);
        });
        body.submit(cx);
        assert_eq!(
            body.draft()
                .expect("failed draft retained")
                .read(cx)
                .value()
                .as_str(),
            "Check ownership"
        );
    });
    wb.update(cx, |w, _| enable_reviews(w));
    body.update(cx, |body, cx| {
        body.submit(cx);
        assert!(body.draft().is_none());
    });
    let note = cx.read_entity(&wb, |w, _| {
        w.review_threads_for(ReviewTarget::Element(ElementRef::Asset(asset)))
            .expect("threads")
            .next()
            .expect("saved thread")
            .notes[0]
            .entry_id
            .clone()
    });
    let assert_label = |cx: &mut VisualTestContext, expected: &str| {
        cx.read_entity(&body, |body, cx| {
            assert_eq!(body.note_change_label(wb.read(cx), &note), expected);
        });
    };
    assert_label(cx, "Target unchanged");
    wb.update(cx, |w, cx| {
        assert!(w.apply_edit(
            &Edit::RenameAsset {
                asset,
                name: "Updated controller".into()
            },
            cx
        ));
    });
    assert_label(cx, "Change status unknown");
    wb.update(cx, |w, cx| w.save(cx).expect("save"));
    assert_label(cx, "Target changed");
    wb.update(cx, |w, cx| {
        w.select_element(Some(Selection::Asset(other)), cx)
    });
    cx.read_entity(&inspector, |i, cx| {
        let next = i.review_thread().expect("other asset discussion");
        assert_eq!(
            next.read(cx).target(),
            Some(ReviewTarget::Element(ElementRef::Asset(other)))
        );
        assert!(next.read(cx).draft().is_none());
    });
}

#[gpui::test]
fn filters_intersect_notes_in_all_grid_variants_and_update_after_resolution(
    cx: &mut TestAppContext,
) {
    let source = Scratch::new();
    let asset = AssetId::new_v7();
    let other = AssetId::new_v7();
    let damage = DamageId::new_v7();
    let threat = ThreatId::new_v7();
    let control = ControlId::new_v7();
    let goal = GoalId::new_v7();
    let claim = ClaimId::new_v7();
    let step = SharedStepId::new_v7();
    let fragment = TreeId::new_v7();
    let tree = TreeId::new_v7();
    let unreviewed_tree = TreeId::new_v7();
    let project = project_with([
        Edit::AddAsset {
            id: other,
            name: "Backup controller".into(),
            properties: vec![0],
        },
        Edit::AddAsset {
            id: asset,
            name: "Main controller".into(),
            properties: vec![0, 3],
        },
        Edit::AddDamage {
            id: damage,
            name: "Service loss".into(),
        },
        Edit::AddThreat {
            id: threat,
            name: "Stop service".into(),
            asset,
            category: 0,
        },
        Edit::AddControl {
            id: control,
            name: "Restart".into(),
        },
        Edit::AddGoal {
            id: goal,
            name: "Recover".into(),
        },
        Edit::AddClaim {
            id: claim,
            name: "Restart logged".into(),
        },
        Edit::AddSharedStep {
            id: step,
            name: "Reach controller".into(),
        },
        Edit::NewFragment {
            id: fragment,
            root: "Enter plant".into(),
        },
        Edit::NewTree {
            id: tree,
            root: "Stop plant".into(),
            threat: Some(threat),
        },
        Edit::NewTree {
            id: unreviewed_tree,
            root: "Interrupt backup".into(),
            threat: None,
        },
    ]);
    let folder = WorkspaceFolder::create(&source.0, &project).expect("create fixture");
    let mut record = folder.load_reviews().expect("empty record");
    for target in [
        ElementRef::Asset(asset),
        ElementRef::Damage(damage),
        ElementRef::Threat(threat),
        ElementRef::Control(control),
        ElementRef::Goal(goal),
        ElementRef::Claim(claim),
        ElementRef::SharedStep(step),
        ElementRef::Tree(fragment),
        ElementRef::Tree(tree),
    ] {
        folder
            .append_review(
                &project,
                &mut record,
                ReviewAction::Start {
                    target: ReviewTarget::Element(target),
                    text: "Check".into(),
                },
                "Test",
                1,
                0,
            )
            .expect("seed review");
    }
    let thread_ids: Vec<_> = record
        .threads()
        .iter()
        .map(|t| t.notes[0].thread_id.clone())
        .collect();
    drop(folder);

    let (wb, cx) = opened(cx, &source);
    let key = |folder| ExplorerKey::Folder(Owner::Project, folder);
    let cases = [
        (Folder::Assets, Selection::Asset(asset)),
        (Folder::Damage, Selection::Damage(damage)),
        (Folder::Threats, Selection::Threat(threat)),
        (Folder::Risks, Selection::Threat(threat)),
        (Folder::Controls, Selection::Control(control)),
        (Folder::Goals, Selection::Goal(goal)),
        (Folder::Claims, Selection::Claim(claim)),
        (Folder::SharedSteps, Selection::SharedStep(step)),
        (Folder::Fragments, Selection::Tree(fragment)),
    ];
    let (assets, problems, trees) = wb.update_in(cx, |w, window, cx| {
        enable_reviews(w);
        for folder in cases
            .map(|(folder, _)| folder)
            .into_iter()
            .chain([Folder::Problems, Folder::Trees])
        {
            w.open(key(folder), window, cx);
        }
        w.set_tree_table_mode(true, cx);
        (
            w.table_tab(key(Folder::Assets)).expect("assets"),
            w.table_tab(key(Folder::Problems)).expect("problems"),
            w.tree_folder_tab(key(Folder::Trees)).expect("tree folder"),
        )
    });
    for (folder, target) in cases {
        let tab = cx.read_entity(&wb, |w, _| w.table_tab(key(folder)).expect("grid"));
        tab.update(cx, |t, cx| {
            t.set_notes_only(true, cx);
            assert_eq!(t.visible_row_count(), 1, "{folder:?}");
            assert_eq!(
                t.displayed_row(0).expect("filtered row").target,
                Some(target)
            );
        });
    }
    problems.update(cx, |t, cx| {
        t.set_notes_only(true, cx);
        let targets: Vec<_> = (0..t.visible_row_count())
            .map(|i| {
                t.displayed_row(i)
                    .expect("problem")
                    .target
                    .expect("reviewed target")
            })
            .collect();
        assert!(targets.contains(&Selection::Damage(damage)));
        assert!(!targets.contains(&Selection::Asset(other)));
    });
    trees.update(cx, |t, cx| {
        let targets: Vec<_> = t.displayed_rows().map(|r| r.target).collect();
        assert_eq!(targets.len(), 2);
        assert!(targets.contains(&Some(Selection::Tree(tree))));
        assert!(targets.contains(&Some(Selection::Tree(unreviewed_tree))));
        t.set_notes_only(true, cx);
        assert_eq!(
            t.displayed_rows().map(|r| r.target).collect::<Vec<_>>(),
            vec![Some(Selection::Tree(tree))]
        );
    });
    assets.update(cx, |t, cx| {
        t.set_notes_only(false, cx);
        let row = (0..t.visible_row_count())
            .find(|&i| {
                t.displayed_row(i)
                    .is_some_and(|r| r.target == Some(Selection::Asset(asset)))
            })
            .expect("main asset");
        t.set_selection(Some(GridSelection::single(row, 0)), cx);
        t.set_notes_only(true, cx);
        assert_eq!(t.selection(), Some(GridSelection::single(0, 0)));
        t.set_column_filter_query("name", "Backup", cx);
        assert_eq!(t.visible_row_count(), 0);
        t.clear_filters(cx);
        assert_eq!(t.visible_row_count(), 2);
        t.set_column_filter_query("name", "controller", cx);
        t.toggle_column_filter_value("name", "Backup controller".into(), cx);
        assert_eq!(
            t.displayed_row(0).expect("column match").target,
            Some(Selection::Asset(other))
        );
        t.set_notes_only(true, cx);
        assert_eq!(t.visible_row_count(), 0);
        t.toggle_column_filter_value("name", "Backup controller".into(), cx);
        assert_eq!(
            t.displayed_row(0).expect("intersection").target,
            Some(Selection::Asset(asset))
        );
    });
    wb.update(cx, |w, cx| {
        let revision = w.workspace().revision();
        for thread_id in thread_ids {
            w.append_review(ReviewAction::Resolve { thread_id }, cx)
                .expect("resolve");
        }
        assert_eq!(w.workspace().revision(), revision);
        assert!(!w.has_unsaved_changes());
    });
    for folder in cases
        .map(|(folder, _)| folder)
        .into_iter()
        .chain([Folder::Problems])
    {
        let tab = cx.read_entity(&wb, |w, _| w.table_tab(key(folder)).expect("grid"));
        cx.read_entity(&tab, |t, _| {
            assert_eq!(t.visible_row_count(), 0, "{folder:?}")
        });
    }
    cx.read_entity(&trees, |t, _| assert_eq!(t.displayed_rows().count(), 0));
}
