#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use aegis_client::commands::Edit;
use aegis_client::folder::WorkspaceFolder;
use aegis_client::i18n::{Catalog, Language};
use aegis_client::license_file::LocalLicense;
use aegis_client::review::{ReviewAction, ReviewChange};
use aegis_client::settings::Appearance;
use aegis_model::{ElementRef, Methodology, NodeId, Project, ReviewTarget};
use aegis_workbench::app::{Workbench, apply_appearance, bind_all};
use gpui::{TestAppContext, VisualContext as _};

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
    drop(WorkspaceFolder::create(&source.0, &project).expect("create project"));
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
        assert!(!w.can_add_review());
        w.set_license(Some(LocalLicense {
            customer: "Test".into(),
            editing: true,
            grace: false,
            days_left: Some(5),
        }));
        let target = ElementRef::ItemDescription;
        let id = w
            .append_review(
                ReviewAction::Start {
                    target: ReviewTarget::Element(target),
                    text: "Check scope".into(),
                },
                cx,
            )
            .expect("append");
        assert_eq!(w.review_write_result(id), Some(&Ok(())));
        let note = w.review_threads().expect("record")[0].notes[0]
            .entry_id
            .clone();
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
        fs::remove_file(&copy_record).expect("remove copy record");
        fs::create_dir(&copy_record).expect("obstruct review file");
        assert!(
            w.append_review(
                ReviewAction::Start {
                    target: ReviewTarget::Element(target),
                    text: "Cannot write".into(),
                },
                cx,
            )
            .is_err()
        );
        assert_eq!(w.review_threads().expect("prior record").len(), 1);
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
