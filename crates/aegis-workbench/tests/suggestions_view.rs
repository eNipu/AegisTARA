//! Headless interaction tests for Gear 1 tree suggestion review.
#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::rc::Rc;

use aegis_client::commands::Edit;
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

fn drawn(cx: &mut VisualTestContext, selector: String) -> bool {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.debug_bounds(selector.leak()).is_some()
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
    // The built-in sample ships one tree; add a second so the test can check
    // that ghosts stay scoped to their own tree tab.
    let other_tree = TreeId::new_v7();
    cx.update(|_, cx| {
        wb.update(cx, |w, cx| {
            assert!(w.apply_edit(
                &Edit::NewTree {
                    id: other_tree,
                    root: "Second sample tree".into(),
                    threat: None,
                },
                cx,
            ));
        });
    });
    cx.run_until_parked();
    let (tab, inspector, root) = cx.read_entity(&wb, |w, cx| {
        let project = w.workspace().project();
        let model = project
            .attack_tree_idx(&tree)
            .and_then(|idx| project.attack_tree(idx))
            .expect("sample tree");
        (
            w.active_tree_tab(cx).expect("tree tab"),
            w.inspector().clone(),
            model.id_of(model.root()).expect("root node"),
        )
    });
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
    cx.read_entity(&wb, |w, _| {
        assert!(rows.iter().all(|&(_, node)| !contains(w, tree, node)));
    });
    let (rejected, rejected_node) = rows[1];
    let (accepted, accepted_node) = rows[2];
    cx.update(|window, cx| {
        tab.update(cx, |t, cx| {
            t.select_node(root, cx);
            t.open_menu(rejected_node, window, cx);
            assert!(t.menu_actions().is_empty());
            t.toggle_library(cx);
        });
    });
    let selected = Some(Selection::TreeNode(tree, root));
    assert_eq!(cx.read_entity(&inspector, |i, _| i.selection()), selected);

    click(cx, &format!("tree-ghost-{rejected_node}"));
    assert!(drawn(cx, format!("tree-suggestion-selected-{rejected}")));
    assert_eq!(cx.read_entity(&inspector, |i, _| i.selection()), selected);
    cx.simulate_keystrokes("f2 shift-f10 delete");
    cx.update(|window, cx| {
        tab.update(cx, |t, cx| {
            assert_eq!(t.selected_node(), Some(root));
            assert!(t.library().is_none());
            assert!(!t.is_renaming());
            assert!(!t.begin_rename(window, cx));
            t.open_menu(root, window, cx);
            assert!(t.menu_actions().is_empty());
            t.add_child(None, "Refused step", cx);
            t.cycle_selected_gate(cx);
            t.toggle_library(cx);
            t.library_pick(Some(0), cx);
            assert!(t.library().and_then(|l| l.picked_item()).is_some());
            t.insert_library(cx);
            t.toggle_library(cx);
        });
    });
    assert_eq!(digest(cx), initial);

    click(cx, &format!("tree-suggestion-reject-{rejected}"));
    assert_eq!(digest(cx), initial);
    assert!(!drawn(cx, format!("tree-ghost-{rejected_node}")));
    assert!(!drawn(cx, format!("tree-suggestion-selected-{rejected}")));
    cx.update(|window, cx| {
        tab.update(cx, |t, cx| {
            assert!(t.begin_rename(window, cx));
            t.cancel_rename(window, cx);
        });
    });
    let after_reject: Vec<_> = rows
        .iter()
        .copied()
        .filter(|&(id, _)| id != rejected)
        .collect();
    assert_eq!(
        cx.read_entity(&wb, |w, _| pending(w)),
        (branch, after_reject)
    );
    click(cx, &format!("tree-ghost-{accepted_node}"));
    assert!(drawn(cx, format!("tree-suggestion-selected-{accepted}")));
    for _ in 0..3 {
        click(cx, "tree-detail-mode");
    }
    assert!(drawn(cx, format!("tree-detail-feasibility-{root}-0")));
    assert!(drawn(cx, format!("tree-ghost-{accepted_node}")));
    let factor_count = cx.read_entity(&wb, |w, _| {
        w.workspace()
            .project()
            .methodology()
            .feasibility_factors()
            .len()
    });
    for (group, count) in [("factor", factor_count), ("feasibility", 2), ("risk", 2)] {
        for index in 0..count {
            assert!(!drawn(
                cx,
                format!("tree-detail-{group}-{accepted_node}-{index}")
            ));
        }
    }
    click(cx, &format!("tree-suggestion-accept-{accepted}"));
    assert!(!drawn(cx, format!("tree-ghost-{accepted_node}")));
    assert!(drawn(cx, format!("tree-committed-node-{accepted_node}")));
    assert!(!drawn(cx, format!("tree-suggestion-selected-{accepted}")));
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

    let remaining_node = rows[0].1;
    assert!(drawn(cx, format!("tree-ghost-{remaining_node}")));
    let open = |cx: &mut VisualTestContext, target| {
        cx.update(|window, cx| {
            wb.update(cx, |w, cx| {
                w.open_target(Selection::Tree(target), window, cx)
            });
        });
        cx.run_until_parked();
    };
    open(cx, other_tree);
    assert_eq!(
        cx.read_entity(&wb, |w, cx| {
            w.active_tree_tab(cx)
                .expect("second tree tab")
                .read(cx)
                .tree_id()
        }),
        other_tree
    );
    assert!(!drawn(cx, format!("tree-ghost-{remaining_node}")));
    open(cx, tree);
    assert!(drawn(cx, format!("tree-ghost-{remaining_node}")));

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
