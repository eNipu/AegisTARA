//! Headless interaction tests for Gear 1 tree suggestion review.
#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::rc::Rc;

use aegis_client::i18n::{Catalog, Language};
use aegis_client::settings::Appearance;
use aegis_client::suggest::TreeSuggestionAction;
use aegis_client::view::Selection;
use aegis_model::{GhostPreview, NodeId, SuggestionId, TreeId};
use aegis_workbench::app::{Workbench, apply_appearance, bind_all};
use gpui::{AppContext as _, Entity, Modifiers, TestAppContext, VisualTestContext};

fn open_tree(
    cx: &mut TestAppContext,
    read_only: bool,
) -> (Entity<Workbench>, TreeId, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        bind_all(cx);
    });
    let catalog = Rc::new(Catalog::load(Language::En));
    let (wb, vcx) = cx.add_window_view(|window, cx| {
        apply_appearance(Appearance::Light, window, cx);
        Workbench::new(catalog, Appearance::Light, None, window, cx)
    });
    let tree = vcx.read_entity(&wb, |w, _| {
        w.workspace()
            .project()
            .attack_trees()
            .next()
            .expect("sample tree")
            .1
    });
    vcx.update(|window, cx| {
        wb.update(cx, |w, cx| {
            if read_only {
                w.set_read_only(Some("Locked for review".into()), cx);
            }
            w.open_target(Selection::Tree(tree), window, cx);
        });
    });
    vcx.run_until_parked();
    (wb, tree, vcx)
}

fn click(cx: &mut VisualTestContext, selector: &str) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let bounds = cx
        .debug_bounds(selector.to_owned().leak())
        .unwrap_or_else(|| panic!("missing {selector}"));
    cx.simulate_click(bounds.center(), Modifiers::default());
    cx.run_until_parked();
}

fn pending(w: &Workbench) -> (SuggestionId, Vec<(SuggestionId, NodeId)>) {
    let branch = w.workspace().suggestions().expect("pending branch");
    let items = branch
        .items()
        .iter()
        .map(|item| {
            let GhostPreview::TreeNode { id, .. } = item.preview() else {
                panic!("expected tree proposal");
            };
            (item.id(), *id)
        })
        .collect();
    (branch.id(), items)
}

fn contains(w: &Workbench, tree: TreeId, node: NodeId) -> bool {
    let project = w.workspace().project();
    project
        .attack_tree_idx(&tree)
        .and_then(|idx| project.attack_tree(idx))
        .is_some_and(|tree| tree.idx_of(&node).is_some())
}

#[gpui::test]
fn toolbar_reviews_exact_proposals_and_bulk_accept_is_one_undo(cx: &mut TestAppContext) {
    let (wb, tree, cx) = open_tree(cx, false);
    let digest = |cx: &mut VisualTestContext| {
        cx.read_entity(&wb, |w, _| {
            w.workspace().project().snapshot_digest().expect("digest")
        })
    };
    let initial = digest(cx);
    click(cx, "tree-suggest-steps");
    let (branch, rows) = cx.read_entity(&wb, |w, _| pending(w));
    assert!(rows.len() >= 3);
    assert_eq!(digest(cx), initial);
    let (rejected, rejected_node) = rows[1];
    let (accepted, accepted_node) = rows[2];
    click(cx, &format!("tree-suggestion-reject-{rejected}"));
    assert_eq!(digest(cx), initial);
    let after_reject: Vec<_> = rows
        .iter()
        .copied()
        .filter(|&(id, _)| id != rejected)
        .collect();
    assert_eq!(
        cx.read_entity(&wb, |w, _| pending(w)),
        (branch, after_reject)
    );
    click(cx, &format!("tree-suggestion-accept-{accepted}"));
    cx.read_entity(&wb, |w, _| {
        assert!(contains(w, tree, accepted_node));
        assert!(!contains(w, tree, rejected_node));
        assert!(
            rows.iter()
                .filter(|&&(id, _)| id != accepted)
                .all(|&(_, node)| !contains(w, tree, node))
        );
        let remaining: Vec<_> = w
            .workspace()
            .suggestions()
            .into_iter()
            .flat_map(|b| b.items())
            .map(|item| item.id())
            .collect();
        assert_eq!(remaining, vec![rows[0].0]);
    });

    let before_bulk = digest(cx);
    click(cx, "tree-suggest-steps");
    let (branch, rows) = cx.read_entity(&wb, |w, _| pending(w));
    assert!(rows.len() >= 2);
    click(cx, &format!("tree-suggestion-accept-all-{branch}"));
    cx.read_entity(&wb, |w, _| {
        assert!(w.workspace().suggestions().is_none());
        assert!(rows.iter().all(|&(_, node)| contains(w, tree, node)));
    });
    cx.update(|window, cx| wb.update(cx, |w, cx| w.run("undo", window, cx)));
    assert_eq!(digest(cx), before_bulk);

    click(cx, "tree-suggest-steps");
    let (branch, _) = cx.read_entity(&wb, |w, _| pending(w));
    click(cx, &format!("tree-suggestion-reject-all-{branch}"));
    assert!(cx.read_entity(&wb, |w, _| w.workspace().suggestions().is_none()));
    assert_eq!(digest(cx), before_bulk);
}

#[gpui::test]
fn read_only_tree_refuses_a_valid_request(cx: &mut TestAppContext) {
    let (wb, _, cx) = open_tree(cx, true);
    let tab = cx
        .read_entity(&wb, |w, cx| w.active_tree_tab(cx))
        .expect("tree tab");
    let initial = cx.read_entity(&wb, |w, _| {
        w.workspace().project().snapshot_digest().expect("digest")
    });
    click(cx, "tree-suggest-steps");
    cx.update(|window, cx| {
        tab.update(cx, |tab, cx| {
            tab.review_suggestion(
                TreeSuggestionAction::Generate {
                    selected_node: None,
                },
                window,
                cx,
            );
        });
    });
    cx.run_until_parked();
    cx.read_entity(&wb, |w, _| {
        assert!(w.workspace().suggestions().is_none());
        assert_eq!(
            w.workspace().project().snapshot_digest().expect("digest"),
            initial
        );
    });
}
