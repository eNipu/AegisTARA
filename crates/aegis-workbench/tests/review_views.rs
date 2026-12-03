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
use aegis_client::review::{ReviewAction, ReviewChange};
use aegis_client::settings::Appearance;
use aegis_client::view::Selection;
use aegis_model::{
    AssetId, ClaimId, ControlId, DamageId, ElementRef, GoalId, Methodology, NodeId, Project,
    ReviewTarget, SharedStepId, ThreatId, TreeId,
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
            ReviewTarget::Element(ElementRef::Asset(asset))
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
            ReviewTarget::Element(ElementRef::Asset(other))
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
