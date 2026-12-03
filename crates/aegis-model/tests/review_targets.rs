//! Typed review targets and operation owner mapping.

use aegis_model::{
    AssetId, AssumptionId, AttackFilter, AttackTree, ClaimId, ComponentId, ConditionId, ControlId,
    ControlStatus, DamageId, DataFlowId, ElementId, ElementKind, ElementRef, GateKind, GoalId,
    InterfaceId, ItemRef, LinkTarget, Methodology, Node, NodeId, Op, PartyId, PartyKind,
    Provenance, ReviewTarget, SharedStepId, StepRef, StepTarget, ThreatId, TreeId, TreeRole,
    TrustBoundaryId,
};

fn targets_of(op: &Op) -> Vec<ReviewTarget> {
    let mut out = Vec::new();
    op.visit_review_targets(|target| out.push(target));
    out
}

#[test]
fn review_target_variants_and_aliases_round_trip() {
    let asset = AssetId::new_v7();
    let damage = DamageId::new_v7();
    let threat = ThreatId::new_v7();
    let tree = TreeId::new_v7();
    let node = NodeId::new_v7();
    let control = ControlId::new_v7();
    let goal = GoalId::new_v7();
    let claim = ClaimId::new_v7();
    let assumption = AssumptionId::new_v7();
    let shared_step = SharedStepId::new_v7();
    let component = ComponentId::new_v7();
    let interface = InterfaceId::new_v7();
    let data_flow = DataFlowId::new_v7();
    let trust_boundary = TrustBoundaryId::new_v7();
    let element = ElementId::new_v7();
    let party = PartyId::new_v7();
    let condition = ConditionId::new_v7();

    let canonical = [
        (
            ReviewTarget::Element(ElementRef::Project),
            "project".to_owned(),
        ),
        (
            ReviewTarget::Element(ElementRef::ItemDescription),
            "item_description".to_owned(),
        ),
        (
            ReviewTarget::Element(ElementRef::ItemScope),
            "item_scope".to_owned(),
        ),
        (
            ReviewTarget::Element(ElementRef::Component(component)),
            format!("component:{component}"),
        ),
        (
            ReviewTarget::Element(ElementRef::Interface(interface)),
            format!("interface:{interface}"),
        ),
        (
            ReviewTarget::Element(ElementRef::DataFlow(data_flow)),
            format!("data_flow:{data_flow}"),
        ),
        (
            ReviewTarget::Element(ElementRef::TrustBoundary(trust_boundary)),
            format!("trust_boundary:{trust_boundary}"),
        ),
        (
            ReviewTarget::Element(ElementRef::Asset(asset)),
            format!("asset:{asset}"),
        ),
        (
            ReviewTarget::Element(ElementRef::Damage(damage)),
            format!("damage:{damage}"),
        ),
        (
            ReviewTarget::Element(ElementRef::Threat(threat)),
            format!("threat:{threat}"),
        ),
        (
            ReviewTarget::Element(ElementRef::Tree(tree)),
            format!("tree:{tree}"),
        ),
        (
            ReviewTarget::Element(ElementRef::Control(control)),
            format!("control:{control}"),
        ),
        (
            ReviewTarget::Element(ElementRef::Goal(goal)),
            format!("goal:{goal}"),
        ),
        (
            ReviewTarget::Element(ElementRef::Claim(claim)),
            format!("claim:{claim}"),
        ),
        (
            ReviewTarget::Element(ElementRef::Assumption(assumption)),
            format!("assumption:{assumption}"),
        ),
        (
            ReviewTarget::Element(ElementRef::SharedStep(shared_step)),
            format!("shared_step:{shared_step}"),
        ),
        (
            ReviewTarget::Element(ElementRef::Element(element)),
            format!("element:{element}"),
        ),
        (ReviewTarget::Party(party), format!("party:{party}")),
        (
            ReviewTarget::Condition(condition),
            format!("condition:{condition}"),
        ),
        (
            ReviewTarget::TreeNode(tree, node),
            format!("tree_node:{tree}:{node}"),
        ),
    ];

    for (target, wire) in canonical {
        assert_eq!(target.to_string(), wire);
        assert_eq!(wire.parse::<ReviewTarget>(), Ok(target));
    }

    let aliases = [
        ("", ReviewTarget::Element(ElementRef::Project)),
        ("  project  ", ReviewTarget::Element(ElementRef::Project)),
        (
            &format!("damage_scenario:{damage}"),
            ReviewTarget::Element(ElementRef::Damage(damage)),
        ),
        (
            &format!("threat_scenario:{threat}"),
            ReviewTarget::Element(ElementRef::Threat(threat)),
        ),
        (
            &format!("attack_tree:{tree}"),
            ReviewTarget::Element(ElementRef::Tree(tree)),
        ),
        (
            &format!("security_control:{control}"),
            ReviewTarget::Element(ElementRef::Control(control)),
        ),
        (
            &format!("cybersecurity_goal:{goal}"),
            ReviewTarget::Element(ElementRef::Goal(goal)),
        ),
        (
            &format!("cybersecurity_claim:{claim}"),
            ReviewTarget::Element(ElementRef::Claim(claim)),
        ),
    ];
    for (raw, expected) in aliases {
        assert_eq!(raw.parse::<ReviewTarget>(), Ok(expected), "alias {raw}");
    }

    for invalid in [
        "unknown",
        "future_target:1234",
        "asset:not-a-uuid",
        &format!("tree_node:{tree}"),
        &format!("tree_node:{tree}:bad"),
        &format!("party:{party}:extra"),
    ] {
        assert!(
            invalid.parse::<ReviewTarget>().is_err(),
            "invalid {invalid}"
        );
    }
}

#[test]
fn ops_identify_stored_owners_without_computed_dependants() {
    let m = Methodology::iso21434_r155().expect("builtin");
    let integrity = m.property("integrity").expect("property");
    let safety = m.impact_category("safety").expect("category");
    let severe = m.level(safety, "severe").expect("level");
    let tampering = m.threat_category("tampering").expect("category");
    let low = m.feasibility_level("low").expect("feasibility");
    let p = Provenance::default();

    let asset = AssetId::new_v7();
    let damage = DamageId::new_v7();
    let threat = ThreatId::new_v7();
    let tree = TreeId::new_v7();
    let control = ControlId::new_v7();
    let goal = GoalId::new_v7();
    let claim = ClaimId::new_v7();
    let assumption = AssumptionId::new_v7();
    let shared_step = SharedStepId::new_v7();
    let component = ComponentId::new_v7();
    let boundary = TrustBoundaryId::new_v7();
    let element = ElementId::new_v7();
    let party = PartyId::new_v7();
    let condition = ConditionId::new_v7();

    assert_eq!(
        targets_of(&Op::SetAssetComponent {
            asset,
            component: Some(component),
            provenance: p.clone(),
        }),
        vec![ReviewTarget::Element(ElementRef::Asset(asset))]
    );
    assert_eq!(
        targets_of(&Op::SetImpact {
            id: damage,
            category: safety,
            level: Some(severe),
            provenance: p.clone(),
        }),
        vec![ReviewTarget::Element(ElementRef::Damage(damage))]
    );
    assert_eq!(
        targets_of(&Op::AddThreatScenario {
            id: threat,
            name: "Spoof".into(),
            asset,
            category: tampering,
            catalog_refs: vec![],
            damages: vec![damage],
            provenance: p.clone(),
        }),
        vec![ReviewTarget::Element(ElementRef::Threat(threat))]
    );
    assert_eq!(
        targets_of(&Op::LinkDamage {
            threat,
            damage,
            provenance: p.clone(),
        }),
        vec![ReviewTarget::Element(ElementRef::Threat(threat))]
    );
    assert_eq!(
        targets_of(&Op::ApplyControl {
            control,
            target: ItemRef::Component(component),
            provenance: p.clone(),
        }),
        vec![ReviewTarget::Element(ElementRef::Control(control))]
    );
    assert_eq!(
        targets_of(&Op::SetControlStatus {
            control,
            status: ControlStatus::Implemented,
            provenance: p.clone(),
        }),
        vec![ReviewTarget::Element(ElementRef::Control(control))]
    );
    assert_eq!(
        targets_of(&Op::LinkGoalParty {
            goal,
            party,
            provenance: p.clone(),
        }),
        vec![ReviewTarget::Element(ElementRef::Goal(goal))]
    );
    assert_eq!(
        targets_of(&Op::LinkClaimAssumption {
            claim,
            assumption,
            provenance: p.clone(),
        }),
        vec![ReviewTarget::Element(ElementRef::Claim(claim))]
    );
    assert_eq!(
        targets_of(&Op::SetAssumptionExcludes {
            id: assumption,
            trees: vec![tree],
            steps: vec![StepRef {
                tree,
                node: NodeId::new_v7(),
            }],
            provenance: p.clone(),
        }),
        vec![ReviewTarget::Element(ElementRef::Assumption(assumption))]
    );
    assert_eq!(
        targets_of(&Op::SetStepFeasibility {
            target: StepTarget::Shared(shared_step),
            level: Some(low),
            provenance: p.clone(),
        }),
        vec![ReviewTarget::Element(ElementRef::SharedStep(shared_step))]
    );
    assert_eq!(
        targets_of(&Op::AddBoundaryComponent {
            boundary,
            component,
            provenance: p.clone(),
        }),
        vec![ReviewTarget::Element(ElementRef::TrustBoundary(boundary))]
    );
    assert_eq!(
        targets_of(&Op::AddElement {
            id: element,
            kind: ElementKind::System,
            name: "ADAS".into(),
            provenance: p.clone(),
        }),
        vec![ReviewTarget::Element(ElementRef::Element(element))]
    );
    assert_eq!(
        targets_of(&Op::LinkElement {
            id: element,
            target: LinkTarget::Threat(threat),
            provenance: p.clone(),
        }),
        vec![ReviewTarget::Element(ElementRef::Element(element))]
    );
    assert_eq!(
        targets_of(&Op::SetProjectLanguages {
            langs: vec!["de".into()].into(),
            provenance: p.clone(),
        }),
        vec![ReviewTarget::Element(ElementRef::Project)]
    );
    assert_eq!(
        targets_of(&Op::SetAttackFilter {
            filter: AttackFilter::default(),
            provenance: p.clone(),
        }),
        vec![ReviewTarget::Element(ElementRef::Project)]
    );
    assert_eq!(
        targets_of(&Op::SetDescription {
            target: ElementRef::ItemScope,
            text: "In scope".into(),
            provenance: p.clone(),
        }),
        vec![ReviewTarget::Element(ElementRef::ItemScope)]
    );
    assert_eq!(
        targets_of(&Op::SetExternalRefs {
            target: ElementRef::Asset(asset),
            refs: vec![].into(),
            provenance: p.clone(),
        }),
        vec![ReviewTarget::Element(ElementRef::Asset(asset))]
    );
    // Trace links belong to the source (`from`), not `to`.
    assert_eq!(
        targets_of(&Op::SetTraceLink {
            from: ElementRef::Threat(threat),
            to: ElementRef::Asset(asset),
            link: None,
            provenance: p.clone(),
        }),
        vec![ReviewTarget::Element(ElementRef::Threat(threat))]
    );
    assert_eq!(
        targets_of(&Op::NeedCondition {
            element: ElementRef::Component(component),
            condition,
            provenance: p.clone(),
        }),
        vec![ReviewTarget::Element(ElementRef::Component(component))]
    );
    assert_eq!(
        targets_of(&Op::AddParty {
            id: party,
            name: "OEM".into(),
            kind: PartyKind::Customer,
            provenance: p.clone(),
        }),
        vec![ReviewTarget::Party(party)]
    );
    assert_eq!(
        targets_of(&Op::SetConditionPresent {
            id: condition,
            present: true,
            provenance: p.clone(),
        }),
        vec![ReviewTarget::Condition(condition)]
    );
    assert_eq!(
        targets_of(&Op::SetAssetProperties {
            id: asset,
            properties: [integrity].into_iter().collect(),
            provenance: p,
        }),
        vec![ReviewTarget::Element(ElementRef::Asset(asset))]
    );
}

#[test]
fn tree_and_node_ops_emit_nodes_edges_and_trees() {
    let m = Methodology::iso21434_r155().expect("builtin");
    let low = m.feasibility_level("low").expect("feasibility");
    let p = Provenance::default();

    let tree_id = TreeId::new_v7();
    let fragment_id = TreeId::new_v7();
    let root = NodeId::new_v7();
    let child = NodeId::new_v7();
    let shared_step = SharedStepId::new_v7();
    let control = ControlId::new_v7();
    let condition = ConditionId::new_v7();

    let mut tree = AttackTree::new(root, Node::gate(GateKind::Or, "Root")).expect("tree");
    tree.add_child(tree.root(), child, Node::step("Child"))
        .expect("child");

    assert_eq!(
        targets_of(&Op::AddAttackTree {
            role: TreeRole::Threat,
            id: tree_id,
            tree,
            step_feasibility: vec![],
            provenance: p.clone(),
        }),
        vec![
            ReviewTarget::TreeNode(tree_id, root),
            ReviewTarget::TreeNode(tree_id, child),
            ReviewTarget::Element(ElementRef::Tree(tree_id)),
        ]
    );
    assert_eq!(
        targets_of(&Op::RemoveAttackTree { id: tree_id }),
        vec![ReviewTarget::Element(ElementRef::Tree(tree_id))]
    );

    let edge_expected = vec![
        ReviewTarget::TreeNode(tree_id, root),
        ReviewTarget::TreeNode(tree_id, child),
        ReviewTarget::Element(ElementRef::Tree(tree_id)),
    ];
    assert_eq!(
        targets_of(&Op::AddTreeNode {
            tree: tree_id,
            parent: root,
            id: child,
            node: Node::step("Child"),
            index: 1,
            position: 0,
            provenance: p.clone(),
        }),
        edge_expected
    );
    assert_eq!(
        targets_of(&Op::LinkTreeNode {
            tree: tree_id,
            parent: root,
            child,
            position: 0,
            slot: 0,
            provenance: p.clone(),
        }),
        edge_expected
    );
    assert_eq!(
        targets_of(&Op::UnlinkTreeNode {
            tree: tree_id,
            parent: root,
            child,
            provenance: p.clone(),
        }),
        edge_expected
    );

    let node_expected = vec![
        ReviewTarget::TreeNode(tree_id, child),
        ReviewTarget::Element(ElementRef::Tree(tree_id)),
    ];
    for op in [
        Op::RemoveTreeNode {
            tree: tree_id,
            id: child,
            provenance: p.clone(),
        },
        Op::RenameTreeNode {
            tree: tree_id,
            id: child,
            label: "Renamed".into(),
            provenance: p.clone(),
        },
        Op::SetTreeNodeGate {
            tree: tree_id,
            id: child,
            gate: GateKind::And,
            provenance: p.clone(),
        },
        Op::SetTreeNodeKind {
            tree: tree_id,
            id: child,
            gate: None,
            provenance: p.clone(),
        },
        Op::SetReviewMark {
            tree: tree_id,
            node: child,
            marked: true,
            provenance: p.clone(),
        },
        Op::SetStepMitigation {
            tree: tree_id,
            node: child,
            control,
            feasibility: Some(low),
            provenance: p.clone(),
        },
        Op::UseSharedStep {
            tree: tree_id,
            node: child,
            step: shared_step,
            provenance: p.clone(),
        },
        Op::UnuseSharedStep {
            tree: tree_id,
            node: child,
            provenance: p.clone(),
        },
        Op::UseFragment {
            tree: tree_id,
            node: child,
            fragment: fragment_id,
            provenance: p.clone(),
        },
        Op::UnuseFragment {
            tree: tree_id,
            node: child,
            provenance: p.clone(),
        },
        Op::NeedStepCondition {
            tree: tree_id,
            node: child,
            condition,
            provenance: p.clone(),
        },
        Op::UnneedStepCondition {
            tree: tree_id,
            node: child,
            condition,
            provenance: p.clone(),
        },
        Op::SetStepFeasibility {
            target: StepTarget::Step(tree_id, child),
            level: Some(low),
            provenance: p,
        },
    ] {
        assert_eq!(targets_of(&op), node_expected, "op {op:?}");
    }
}
