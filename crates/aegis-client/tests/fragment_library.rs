//! Converting a live project fragment into a detached library item (144a).

use std::sync::Arc;

use aegis_client::library::fragment_library_item;
use aegis_model::library::{ItemKind, ItemNode, MAX_LIBRARY_ITEM_DEPTH, MAX_LIBRARY_ITEM_NODES};
use aegis_model::{
    AttackTree, GateKind, Methodology, Node, NodeId, Op, Project, Provenance, SharedStepId,
    StepTarget, TreeId, TreeRole,
};

fn snapshot(project: &Project) -> Vec<u8> {
    let mut out = Vec::new();
    project.save(&mut out).expect("save");
    out
}

fn new_project() -> Project {
    Project::new(Arc::new(Methodology::iso21434_r155().expect("builtin")))
}

fn prov() -> Provenance {
    Provenance::human("alice", 1_700_000_000_000)
}

#[test]
fn converts_fragment_with_dag_shared_step_nested_ref_and_optional_ratings() {
    let mut project = new_project();
    let m = Arc::clone(project.methodology());
    let high = m.feasibility_level("high").expect("high");
    let low = m.feasibility_level("low").expect("low");
    let atype = m.attack_types().next().expect("attack type");
    let atype_key = m.attack_type_key(atype).expect("key").to_owned();

    // Inner fragment: AND("Verify chain") -> [Step("Bypass signature")]
    let inner_id = TreeId::new_v7();
    let inner_root = NodeId::new_v7();
    let inner_leaf = NodeId::new_v7();
    let mut inner_tree =
        AttackTree::new(inner_root, Node::gate(GateKind::And, "Verify chain")).expect("inner");
    inner_tree
        .add_child(
            inner_tree.root(),
            inner_leaf,
            Node::step("Bypass signature"),
        )
        .expect("leaf");
    project
        .apply(Op::AddAttackTree {
            id: inner_id,
            tree: inner_tree,
            role: TreeRole::Fragment,
            step_feasibility: Vec::new(),
            provenance: prov(),
        })
        .expect("add inner");
    project
        .apply(Op::SetStepFeasibility {
            target: StepTarget::Step(inner_id, inner_leaf),
            level: Some(low),
            provenance: prov(),
        })
        .expect("inner feas");

    // Shared step with attack type.
    let shared_id = SharedStepId::new_v7();
    project
        .apply(Op::AddSharedStep {
            id: shared_id,
            name: "Inject CAN frame".into(),
            provenance: prov(),
        })
        .expect("add shared");
    project
        .apply(Op::SetStepAttackType {
            target: StepTarget::Shared(shared_id),
            attack_type: Some(atype),
            provenance: prov(),
        })
        .expect("shared atype");

    // Outer fragment with DAG diamond + shared step + nested fragment ref twice.
    let outer_id = TreeId::new_v7();
    let outer_root = NodeId::new_v7();
    let branch_a = NodeId::new_v7();
    let branch_b = NodeId::new_v7();
    let diamond = NodeId::new_v7();
    let ref_a = NodeId::new_v7();
    let ref_b = NodeId::new_v7();
    let mut outer =
        AttackTree::new(outer_root, Node::gate(GateKind::Or, "Compromise ECU")).expect("outer");
    let ba_idx = outer
        .add_child(outer.root(), branch_a, Node::gate(GateKind::And, "Path A"))
        .expect("ba");
    let bb_idx = outer
        .add_child(
            outer.root(),
            branch_b,
            Node::gate(GateKind::SeqAnd, "Path B"),
        )
        .expect("bb");
    outer
        .add_child(ba_idx, diamond, Node::step("Local placeholder"))
        .expect("diamond");
    outer
        .add_child(ba_idx, ref_a, Node::step("Ref 1"))
        .expect("ref1");
    outer
        .add_child(bb_idx, ref_b, Node::step("Ref 2"))
        .expect("ref2");
    project
        .apply(Op::AddAttackTree {
            id: outer_id,
            tree: outer,
            role: TreeRole::Fragment,
            step_feasibility: Vec::new(),
            provenance: prov(),
        })
        .expect("add outer");
    project
        .apply(Op::LinkTreeNode {
            tree: outer_id,
            parent: branch_b,
            child: diamond,
            position: 0,
            slot: 0,
            provenance: prov(),
        })
        .expect("link diamond");
    project
        .apply(Op::UseSharedStep {
            tree: outer_id,
            node: diamond,
            step: shared_id,
            provenance: prov(),
        })
        .expect("bind shared");
    project
        .apply(Op::SetStepFeasibility {
            target: StepTarget::Shared(shared_id),
            level: Some(high),
            provenance: prov(),
        })
        .expect("set high");
    for r in [ref_a, ref_b] {
        project
            .apply(Op::UseFragment {
                tree: outer_id,
                node: r,
                fragment: inner_id,
                provenance: prov(),
            })
            .expect("bind frag");
    }

    let before = snapshot(&project);
    let without_ratings =
        fragment_library_item(&project, outer_id, "ecu-frag-1".into(), false).expect("export");
    assert_eq!(snapshot(&project), before, "project snapshot unchanged");
    assert_eq!(without_ratings.id, "ecu-frag-1");
    assert_eq!(without_ratings.kind, ItemKind::Fragment);
    assert_eq!(without_ratings.name, "Compromise ECU");
    assert!(without_ratings.aliases.is_empty());
    assert!(without_ratings.tags.is_empty());
    assert!(without_ratings.facets.is_empty());
    assert!(without_ratings.notes.is_empty());
    assert!(without_ratings.system.is_none());

    let expected_step = |feas: Option<&str>| ItemNode {
        label: "Inject CAN frame".into(),
        gate: None,
        feasibility: feas.map(str::to_owned),
        attack_type: Some(atype_key.clone()),
        children: Vec::new(),
        needs: Vec::new(),
        key: None,
    };
    let expected_inner = |feas: Option<&str>| ItemNode {
        label: "Verify chain".into(),
        gate: Some(GateKind::And),
        feasibility: None,
        attack_type: None,
        children: vec![ItemNode {
            label: "Bypass signature".into(),
            gate: None,
            feasibility: feas.map(str::to_owned),
            attack_type: None,
            children: Vec::new(),
            needs: Vec::new(),
            key: None,
        }],
        needs: Vec::new(),
        key: None,
    };
    assert_eq!(
        without_ratings.tree,
        ItemNode {
            label: "Compromise ECU".into(),
            gate: Some(GateKind::Or),
            feasibility: None,
            attack_type: None,
            children: vec![
                ItemNode {
                    label: "Path A".into(),
                    gate: Some(GateKind::And),
                    feasibility: None,
                    attack_type: None,
                    children: vec![expected_step(None), expected_inner(None)],
                    needs: Vec::new(),
                    key: None,
                },
                ItemNode {
                    label: "Path B".into(),
                    gate: Some(GateKind::SeqAnd),
                    feasibility: None,
                    attack_type: None,
                    children: vec![expected_step(None), expected_inner(None)],
                    needs: Vec::new(),
                    key: None,
                },
            ],
            needs: Vec::new(),
            key: None,
        }
    );

    let with_ratings =
        fragment_library_item(&project, outer_id, "ecu-frag-2".into(), true).expect("with ratings");
    assert_eq!(
        with_ratings.tree.children[0].children[0]
            .feasibility
            .as_deref(),
        Some("high")
    );
    assert_eq!(
        with_ratings.tree.children[0].children[1].children[0]
            .feasibility
            .as_deref(),
        Some("low")
    );
    assert_eq!(snapshot(&project), before);
}

#[test]
fn rejects_unknown_ordinary_invalid_id_and_oversized_expansions() {
    let mut project = new_project();

    // Unknown tree ID.
    assert!(fragment_library_item(&project, TreeId::new_v7(), "id-1".into(), false).is_err());

    // Ordinary (non-fragment) tree.
    let ord_id = TreeId::new_v7();
    let ord = AttackTree::new(NodeId::new_v7(), Node::step("Ordinary")).expect("ord");
    project
        .apply(Op::AddAttackTree {
            id: ord_id,
            tree: ord,
            role: TreeRole::Threat,
            step_feasibility: Vec::new(),
            provenance: prov(),
        })
        .expect("add ord");
    assert!(fragment_library_item(&project, ord_id, "id-2".into(), false).is_err());

    // Invalid item ID.
    let frag_id = TreeId::new_v7();
    let frag = AttackTree::new(NodeId::new_v7(), Node::step("Valid")).expect("frag");
    project
        .apply(Op::AddAttackTree {
            id: frag_id,
            tree: frag,
            role: TreeRole::Fragment,
            step_feasibility: Vec::new(),
            provenance: prov(),
        })
        .expect("add frag");
    assert!(fragment_library_item(&project, frag_id, "bad id!".into(), false).is_err());

    // Exact depth limit (32) succeeds; depth limit + 1 (via nested fragment) fails.
    let make_chain = |project: &mut Project, depth: usize| -> (TreeId, NodeId) {
        let tid = TreeId::new_v7();
        let mut t = AttackTree::new(NodeId::new_v7(), Node::gate(GateKind::Or, "L1")).expect("t");
        let mut cur = t.root();
        for level in 2..depth {
            cur = t
                .add_child(
                    cur,
                    NodeId::new_v7(),
                    Node::gate(GateKind::Or, format!("L{level}")),
                )
                .expect("g");
        }
        let leaf = NodeId::new_v7();
        t.add_child(cur, leaf, Node::step("Leaf")).expect("leaf");
        project
            .apply(Op::AddAttackTree {
                id: tid,
                tree: t,
                role: TreeRole::Fragment,
                step_feasibility: Vec::new(),
                provenance: prov(),
            })
            .expect("add chain");
        (tid, leaf)
    };
    let (ok_depth, ok_leaf) = make_chain(&mut project, MAX_LIBRARY_ITEM_DEPTH);
    assert!(fragment_library_item(&project, ok_depth, "ok-depth".into(), false).is_ok());

    let (two_level, _) = make_chain(&mut project, 2);
    project
        .apply(Op::UseFragment {
            tree: ok_depth,
            node: ok_leaf,
            fragment: two_level,
            provenance: prov(),
        })
        .expect("nest at max depth");
    assert!(fragment_library_item(&project, ok_depth, "too-deep".into(), false).is_err());

    // Expansion exceeding MAX_LIBRARY_ITEM_NODES (256) even though source trees fit separately.
    let child_id = TreeId::new_v7();
    let mut child =
        AttackTree::new(NodeId::new_v7(), Node::gate(GateKind::Or, "Child")).expect("c");
    for i in 0..20 {
        child
            .add_child(child.root(), NodeId::new_v7(), Node::step(format!("S{i}")))
            .expect("s");
    }
    project
        .apply(Op::AddAttackTree {
            id: child_id,
            tree: child,
            role: TreeRole::Fragment,
            step_feasibility: Vec::new(),
            provenance: prov(),
        })
        .expect("add child");

    let parent_id = TreeId::new_v7();
    let mut parent =
        AttackTree::new(NodeId::new_v7(), Node::gate(GateKind::Or, "Parent")).expect("p");
    let mut refs = Vec::new();
    for i in 0..13 {
        let nid = NodeId::new_v7();
        parent
            .add_child(parent.root(), nid, Node::step(format!("R{i}")))
            .expect("r");
        refs.push(nid);
    }
    project
        .apply(Op::AddAttackTree {
            id: parent_id,
            tree: parent,
            role: TreeRole::Fragment,
            step_feasibility: Vec::new(),
            provenance: prov(),
        })
        .expect("add parent");
    for nid in refs {
        project
            .apply(Op::UseFragment {
                tree: parent_id,
                node: nid,
                fragment: child_id,
                provenance: prov(),
            })
            .expect("link");
    }
    const {
        assert!(MAX_LIBRARY_ITEM_NODES < 1 + 13 * 21);
    };
    let before = snapshot(&project);
    assert!(fragment_library_item(&project, parent_id, "too-big".into(), false).is_err());
    assert_eq!(snapshot(&project), before);
}
