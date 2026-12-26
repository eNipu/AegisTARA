//! Attacker types in the client: edits, inspector, shared steps, fragments,
//! attacker profile chips, exclusion reasons, report rows and undo labels (139d).

use std::sync::Arc;

use aegis_client::attacker_profile::{
    attacker_profile_view, select_all_attacker_types_edit, toggle_attacker_type_edit,
};
use aegis_client::commands::{Edit, EditError};
use aegis_client::exclusion::excluded_entries;
use aegis_client::i18n::{Catalog, Language};
use aegis_client::inspector::inspector_view;
use aegis_client::report::{
    Block, ReportContext, ReportDoc, ReportLanguage, ReportOptions, ReportProfile,
    report_doc_with_options,
};
use aegis_client::view::{Selection, UiState, inspector};
use aegis_client::workspace::{Origin, Workspace};
use aegis_model::{
    AttackTree, AttackerType, GateKind, Methodology, Node, NodeId, Op, Provenance, SharedStepId,
    TreeId,
};

fn prov() -> Provenance {
    Provenance::human("tester", 1_792_956_600_000)
}

fn apply(ws: &mut Workspace, edit: Edit) {
    let ops = edit.to_ops(ws.project(), "tester", 1).expect("ops");
    assert!(!ops.is_empty(), "edit unexpectedly unchanged: {edit:?}");
    ws.apply(ops.clone(), Origin::Edit)
        .unwrap_or_else(|e| panic!("edit applies: {e}\n{ops:?}"));
}

fn exact_undo(ws: &mut Workspace, edit: Edit) {
    let before = ws.project().clone();
    apply(ws, edit);
    assert!(*ws.project() != before, "edit did not change the project");
    ws.undo().expect("single undo");
    assert!(
        *ws.project() == before,
        "single undo did not restore the project"
    );
}

struct Fixture {
    ws: Workspace,
    tree: TreeId,
    gate: NodeId,
    step: NodeId,
    other: NodeId,
}

/// Root OR gate -> AND gate -> (step, other step); every step rated high.
fn fixture() -> Fixture {
    let m = Arc::new(Methodology::iso21434_r155().expect("builtin"));
    let high = m.feasibility_level("high").expect("high");
    let mut ws = Workspace::empty(Arc::clone(&m));
    let (tree, root, gate, step, other, side) = (
        TreeId::new_v7(),
        NodeId::new_v7(),
        NodeId::new_v7(),
        NodeId::new_v7(),
        NodeId::new_v7(),
        NodeId::new_v7(),
    );
    let mut t = AttackTree::new(root, Node::gate(GateKind::Or, "Root")).expect("root");
    let g = t
        .add_child(t.root(), gate, Node::gate(GateKind::And, "Reach bus"))
        .expect("gate");
    t.add_child(g, step, Node::step("Bribe technician"))
        .expect("step");
    t.add_child(g, other, Node::step("Tap bus")).expect("other");
    t.add_child(t.root(), side, Node::step("Remote exploit"))
        .expect("side");
    ws.apply(
        vec![Op::AddAttackTree {
            role: Default::default(),
            id: tree,
            tree: t,
            step_feasibility: vec![(step, high), (other, high), (side, high)],
            provenance: prov(),
        }],
        Origin::Edit,
    )
    .expect("tree");
    Fixture {
        ws,
        tree,
        gate,
        step,
        other,
    }
}

fn insider(ws: &Workspace) -> (usize, AttackerType) {
    let m = ws.project().methodology();
    let t = m.attacker_type("insider").expect("insider");
    let pos = m.attacker_types().position(|x| x == t).expect("position");
    (pos, t)
}

fn node_type(ws: &Workspace, tree: TreeId, node: NodeId) -> Option<AttackerType> {
    let p = ws.project();
    let t = p.attack_tree_idx(&tree)?;
    let n = p.attack_tree(t)?.idx_of(&node)?;
    p.step_attacker_type(t, n)
}

fn typed() -> Fixture {
    let mut f = fixture();
    let (pos, _) = insider(&f.ws);
    apply(
        &mut f.ws,
        Edit::SetStepAttackerType {
            tree: f.tree,
            node: f.step,
            attacker_type: Some(pos),
        },
    );
    f
}

#[test]
fn set_step_attacker_type_sets_and_undoes_exactly() {
    let mut f = fixture();
    let (pos, t) = insider(&f.ws);
    let edit = Edit::SetStepAttackerType {
        tree: f.tree,
        node: f.step,
        attacker_type: Some(pos),
    };
    exact_undo(&mut f.ws, edit.clone());
    apply(&mut f.ws, edit);
    assert_eq!(node_type(&f.ws, f.tree, f.step), Some(t));
    assert_eq!(
        Edit::SetStepAttackerType {
            tree: f.tree,
            node: f.step,
            attacker_type: Some(99),
        }
        .to_ops(f.ws.project(), "tester", 1),
        Err(EditError::UnknownChoice)
    );
}

#[test]
fn inspector_lists_attacker_types_and_shows_the_row() {
    let f = typed();
    let (pos, _) = insider(&f.ws);
    let ui = UiState {
        selected_tree: Some(f.tree),
        selected_node: Some(f.step),
        ..UiState::default()
    };
    let view = inspector(&f.ws, &ui).expect("inspector");
    assert_eq!(view.attacker_types.len(), 4);
    assert_eq!(view.attacker_type, Some(pos));
    assert_eq!(view.attacker_types[pos].label, "Insider");

    for (lang, label, row) in [
        (Language::En, "Insider", "Attacker type"),
        (Language::Ja, "内部関係者", "攻撃者タイプ"),
    ] {
        let catalog = Catalog::load(lang);
        let iv = inspector_view(&f.ws, Selection::TreeNode(f.tree, f.step), &catalog)
            .expect("inspector view");
        let field = iv
            .fields
            .iter()
            .find(|x| x.label == row)
            .unwrap_or_else(|| panic!("{row} row in {:?}", iv.fields));
        assert_eq!(field.value, label);
        let untyped = inspector_view(&f.ws, Selection::TreeNode(f.tree, f.other), &catalog)
            .expect("inspector view");
        assert!(!untyped.fields.iter().any(|x| x.label == row));
    }
}

#[test]
fn make_shared_and_unshare_keep_the_attacker_type() {
    let mut f = typed();
    let (_, t) = insider(&f.ws);
    let id = SharedStepId::new_v7();
    let make = Edit::MakeShared {
        tree: f.tree,
        node: f.step,
        id,
    };
    exact_undo(&mut f.ws, make.clone());
    apply(&mut f.ws, make);
    let p = f.ws.project();
    let shared = p
        .shared_step_idx(&id)
        .and_then(|i| p.shared_step(i))
        .expect("shared step");
    assert_eq!(shared.attacker_type(), Some(t));
    let catalog = Catalog::load(Language::En);
    let iv = inspector_view(&f.ws, Selection::SharedStep(id), &catalog).expect("view");
    assert!(
        iv.fields
            .iter()
            .any(|x| x.label == "Attacker type" && x.value == "Insider")
    );

    let unshare = Edit::Unshare {
        tree: f.tree,
        node: f.step,
    };
    exact_undo(&mut f.ws, unshare.clone());
    apply(&mut f.ws, unshare);
    assert_eq!(node_type(&f.ws, f.tree, f.step), Some(t));
}

#[test]
fn removing_a_typed_step_undoes_exactly() {
    let mut f = typed();
    let before = f.ws.project().clone();
    apply(
        &mut f.ws,
        Edit::RemoveTreeNode {
            tree: f.tree,
            node: f.step,
        },
    );
    f.ws.undo().expect("undo");
    assert_eq!(f.ws.project(), &before);
}

#[test]
fn extracting_a_fragment_keeps_the_attacker_type() {
    let mut f = typed();
    let (_, t) = insider(&f.ws);
    let id = TreeId::new_v7();
    let edit = Edit::MakeSharedFragment {
        tree: f.tree,
        node: f.gate,
        id,
    };
    exact_undo(&mut f.ws, edit.clone());
    apply(&mut f.ws, edit);
    let p = f.ws.project();
    let frag_idx = p.attack_tree_idx(&id).expect("fragment tree");
    let frag = p.attack_tree(frag_idx).expect("fragment");
    let typed: Vec<_> = frag
        .iter()
        .filter_map(|(idx, _, node)| {
            p.step_attacker_type(frag_idx, idx)
                .map(|ty| (node.label().to_owned(), ty))
        })
        .collect();
    assert_eq!(typed, vec![("Bribe technician".to_owned(), t)]);
}

#[test]
fn attacker_profile_chips_toggle_and_reason_text() {
    let mut f = typed();
    let (_, t) = insider(&f.ws);
    let catalog = Catalog::load(Language::En);
    let view = attacker_profile_view(&f.ws, &catalog);
    assert_eq!(view.attacker_types.len(), 4);
    assert!(view.all_attacker_types_selected);
    assert_eq!(view.attacker_types_label, "Attacker types");

    let edit = toggle_attacker_type_edit(f.ws.project(), t);
    apply(&mut f.ws, edit);
    let view = attacker_profile_view(&f.ws, &catalog);
    let chip = view
        .attacker_types
        .iter()
        .find(|c| c.key == "insider")
        .expect("insider chip");
    assert!(!chip.included);
    assert_eq!(chip.label, "Insider");
    assert!(!view.all_attacker_types_selected);
    assert!(!view.is_default);
    let entries = excluded_entries(f.ws.project());
    let entry = entries
        .iter()
        .find(|(item, _)| item.contains("Bribe technician"))
        .unwrap_or_else(|| panic!("typed step excluded: {entries:?}"));
    assert_eq!(entry.1, "Outside attacker profile: attacker type Insider");
    assert!(!entries.iter().any(|(item, _)| item.contains("Tap bus")));

    let edit = select_all_attacker_types_edit(f.ws.project());
    apply(&mut f.ws, edit);
    let view = attacker_profile_view(&f.ws, &catalog);
    assert!(view.all_attacker_types_selected);
    assert!(view.is_default);
    assert!(excluded_entries(f.ws.project()).is_empty());
}

fn ctx() -> ReportContext {
    ReportContext {
        project: "Vehicle".into(),
        user: "Mira Chen".into(),
        now_ms: 1_792_956_600_000,
        seq: 7,
        unsaved: false,
        community: false,
    }
}

fn tables(doc: &ReportDoc) -> impl Iterator<Item = (&Vec<String>, &Vec<Vec<String>>)> {
    doc.blocks.iter().filter_map(|b| match b {
        Block::Table { headers, rows, .. } => Some((headers, rows)),
        _ => None,
    })
}

#[test]
fn report_lists_excluded_attacker_types() {
    let mut f = typed();
    let (_, t) = insider(&f.ws);
    let edit = toggle_attacker_type_edit(f.ws.project(), t);
    apply(&mut f.ws, edit);
    for (lang, r_lang, label) in [
        (Language::En, ReportLanguage::English, "Insider"),
        (Language::Ja, ReportLanguage::Japanese, "内部関係者"),
    ] {
        let cat = Catalog::load(lang);
        let opts = ReportOptions {
            profile: ReportProfile {
                language: r_lang,
                ..ReportProfile::default()
            },
            ..ReportOptions::default()
        };
        let doc = report_doc_with_options(&f.ws, &ctx(), &opts);
        let (_, cover) = tables(&doc).next().expect("cover table");
        let row = cover
            .iter()
            .find(|r| r[0] == cat.tr("report-attacker-profile"))
            .expect("attacker profile cover row");
        let summary = format!(
            "{}: {label}",
            cat.tr("report-attacker-profile-excluded-attacker-types")
        );
        assert!(row[1].contains(&summary), "{row:?}");

        let (_, rows) = tables(&doc)
            .find(|(h, _)| h[0] == cat.tr("report-attacker-profile-factor"))
            .expect("attacker profile table");
        let pos = rows
            .iter()
            .position(|r| r[0] == cat.tr("report-attacker-profile-attacker-type"))
            .expect("attacker type row");
        assert_eq!(rows[pos][2], label);
        assert!(!rows[pos][1].contains(label));
        assert_eq!(
            rows[pos + 1][0],
            cat.tr("report-attacker-profile-scalability")
        );
    }
    assert!(
        Catalog::load(Language::En).tr("report-attacker-profile-attacker-type") == "Attacker type"
    );
}

#[test]
fn undo_labels_name_the_attacker_type() {
    let mut f = fixture();
    let (pos, t) = insider(&f.ws);
    apply(
        &mut f.ws,
        Edit::SetStepAttackerType {
            tree: f.tree,
            node: f.step,
            attacker_type: Some(pos),
        },
    );
    let label = f.ws.undo_label().expect("label").imperative();
    assert!(
        label.contains("attacker type of a step in attack tree"),
        "{label}"
    );
    let id = SharedStepId::new_v7();
    apply(
        &mut f.ws,
        Edit::MakeShared {
            tree: f.tree,
            node: f.other,
            id,
        },
    );
    apply(
        &mut f.ws,
        Edit::SetSharedStepAttackerType {
            shared_step: id,
            attacker_type: Some(t),
        },
    );
    let label = f.ws.undo_label().expect("label").imperative();
    assert!(label.contains("attacker type of shared step"), "{label}");
}
