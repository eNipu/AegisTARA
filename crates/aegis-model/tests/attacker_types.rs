//! Attacker types in methodology packs (APL-07, slice 139a) and on attack
//! steps and shared steps (slice 139b).

use crate::common;

use std::sync::Arc;

use aegis_model::{
    AttackFilter, AttackTree, AttackerType, GateKind, Limit, MAX_ATTACKER_TYPES, Methodology,
    MethodologyDef, MethodologyError, ModelError, Node, NodeId, Op, OpCodec, OpLogReader,
    OpLogWriter, PackError, Project, ProjectEvalCache, Provenance, Reason, SharedStepId,
    StepTarget, StoreError, TreeId, TreeRole, VocabKind,
};

/// A minimal valid pack; `{extra}` is spliced in before `"properties"`.
fn pack(extra: &str) -> String {
    format!(
        r#"{{
"format": "aegis-methodology-pack",
"version": 1,
"methodology": {{
"key": "tiny", "version": "1", "label": "Tiny",
"impact_categories": [{{"key": "harm", "label": "Harm", "levels": [{{"key": "low", "label": "Low"}}, {{"key": "high", "label": "High"}}], "risk_matrix": [["low", "high"], ["high", "high"]]}}],
{extra}"properties": [{{"key": "i", "label": "I"}}],
"threat_categories": [{{"key": "t", "label": "T", "violates": ["i"]}}],
"catalog_schemes": [{{"key": "s", "label": "S", "syntax": {{"prefix": "", "required": 1, "segments": [{{"min": 1, "max": 9}}]}}}}], "feasibility_levels": [{{"key": "low", "label": "Low"}}, {{"key": "high", "label": "High"}}], "risk_levels": [{{"key": "low", "label": "Low"}}, {{"key": "high", "label": "High"}}]
}}
}}
"#
    )
}

fn read(text: &str) -> Result<Methodology, PackError> {
    Methodology::read_pack(text.as_bytes())
}

const TWO: &str = r#""attacker_types": [{"key": "insider", "label": "Insider"}, {"key": "remote", "label": "Remote"}],"#;

#[test]
fn a_pack_with_attacker_types_resolves_keys_and_labels() {
    let text = pack(&format!(
        r#"{TWO} "translations": {{"ja": {{"attacker_types": {{"insider": "内部関係者"}}}}}},"#
    ));
    let m = read(&text).expect("valid");
    assert_eq!(m.attacker_type_count(), 2);
    assert_eq!(m.attacker_types().len(), 2);
    let insider = m.attacker_type("insider").expect("insider");
    let remote = m.attacker_type("remote").expect("remote");
    assert_eq!((insider.index(), remote.index()), (0, 1));
    assert_eq!(m.attacker_type_key(remote), Some("remote"));
    assert_eq!(m.attacker_type_label(insider), Some("Insider"));
    assert_eq!(
        m.attacker_type_label_for_lang(insider, "ja"),
        Some("内部関係者")
    );
    assert_eq!(m.attacker_type_label_for_lang(remote, "ja"), Some("Remote"));
    assert_eq!(
        m.attacker_type_label_for_lang(insider, "de"),
        Some("Insider")
    );
    assert_eq!(m.attacker_type("nobody"), None);
}

#[test]
fn a_duplicate_attacker_type_key_is_refused() {
    let text = pack(
        r#""attacker_types": [{"key": "insider", "label": "A"}, {"key": "insider", "label": "B"}],"#,
    );
    match read(&text) {
        Err(PackError::Methodology(MethodologyError::DuplicateAttackerType(k))) => {
            assert_eq!(&*k, "insider");
        }
        other => panic!("expected DuplicateAttackerType, got {other:?}"),
    }
}

#[test]
fn more_than_the_cap_is_refused_by_the_decoder() {
    let entries: Vec<String> = (0..=MAX_ATTACKER_TYPES)
        .map(|i| format!(r#"{{"key": "a{i}", "label": "A{i}"}}"#))
        .collect();
    let text = pack(&format!(r#""attacker_types": [{}],"#, entries.join(", ")));
    match read(&text) {
        Err(PackError::LimitExceeded(Limit::AttackerTypes { max })) => {
            assert_eq!(max, 32);
        }
        other => panic!("expected the attacker type limit, got {other:?}"),
    }
    // Exactly at the cap still loads.
    let text = pack(&format!(
        r#""attacker_types": [{}],"#,
        entries[..MAX_ATTACKER_TYPES].join(", ")
    ));
    assert_eq!(read(&text).map(|m| m.attacker_type_count()).ok(), Some(32));
}

#[test]
fn an_unknown_field_in_an_entry_is_refused() {
    let text = pack(r#""attacker_types": [{"key": "insider", "label": "Insider", "x": 1}],"#);
    assert!(matches!(read(&text), Err(PackError::Decode { .. })));
}

/// The pack check treats a translation of an undeclared attacker type key
/// exactly as it treats one of an undeclared attack type key.
#[test]
fn a_translation_of_an_undeclared_key_matches_attack_types() {
    let outcome = |list: &str, extra: &str| {
        let text = pack(&format!(
            r#"{extra} "translations": {{"ja": {{"{list}": {{"ghost": "幽霊"}}}}}},"#
        ));
        read(&text).map(|_| ()).map_err(|e| e.to_string())
    };
    let attack = outcome(
        "attack_types",
        r#""attack_types": [{"key": "a", "label": "A"}],"#,
    );
    let attacker = outcome("attacker_types", TWO);
    assert_eq!(attacker, attack);
    // A translation key that is not a valid key is refused by both.
    let bad = |list: &str| {
        let text = pack(&format!(
            r#""translations": {{"ja": {{"{list}": {{"Bad Key": "x"}}}}}},"#
        ));
        read(&text).map(|_| ()).map_err(|e| e.to_string())
    };
    assert!(bad("attacker_types").is_err());
    assert_eq!(bad("attacker_types"), bad("attack_types"));
}

#[test]
fn a_pack_without_the_list_has_none() {
    let m = read(&pack("")).expect("valid");
    assert_eq!(m.attacker_type_count(), 0);
    assert_eq!(m.attacker_types().count(), 0);
    assert_eq!(m.attacker_type("insider"), None);
}

#[test]
fn packs_without_attacker_types_keep_their_digest() {
    // Version 0.1.0 of the CRA pack has no attacker types.
    let m = Methodology::read_pack(Methodology::retired_packs()[0]).expect("retired");
    assert_eq!(m.attacker_type_count(), 0);
    assert_eq!(
        m.pack_digest(),
        "sha256:edc7c3167a254744362c472cf1c367b7c1e2f13d3e7edb9d80b94f76e57f03e9"
    );
}

#[test]
fn the_builtin_iso_pack_ships_four_attacker_types() {
    let m = Methodology::iso21434_r155().expect("built-in");
    assert_eq!(m.attacker_type_count(), 4);
    let want = [
        ("insider", "Insider", "内部関係者"),
        ("vehicle-owner", "Vehicle owner", "車両所有者"),
        ("remote-hacker", "Remote hacker", "リモートハッカー"),
        ("organised-crime", "Organised crime", "組織犯罪"),
    ];
    for (i, (key, en, ja)) in want.into_iter().enumerate() {
        let t = m.attacker_type(key).expect("declared");
        assert_eq!(t.index(), i);
        assert_eq!(m.attacker_type_key(t), Some(key));
        assert_eq!(m.attacker_type_label(t), Some(en));
        assert_eq!(m.attacker_type_label_for_lang(t, "ja"), Some(ja));
    }
}

// ---------------------------------------------------------------------------
// Attacker types on steps and shared steps (slice 139b)
// ---------------------------------------------------------------------------

fn iso() -> Arc<Methodology> {
    Arc::new(Methodology::iso21434_r155().expect("built-in"))
}

fn who() -> Provenance {
    Provenance::human("alice", 7)
}

/// A project with tree `tree` (an OR gate `gate` over the bare step `step`),
/// a second tree whose only step `linked` uses the shared step `shared`, and
/// an unused fragment tree `fragment`.
struct Fx {
    project: Project,
    tree: TreeId,
    gate: NodeId,
    step: NodeId,
    shared: SharedStepId,
    linked_tree: TreeId,
    linked: NodeId,
    fragment: TreeId,
}

fn fixture() -> Fx {
    let mut project = Project::new(iso());
    let (tree, gate, step) = (TreeId::new_v7(), NodeId::new_v7(), NodeId::new_v7());
    let (linked_tree, linked) = (TreeId::new_v7(), NodeId::new_v7());
    let (fragment, shared) = (TreeId::new_v7(), SharedStepId::new_v7());
    let mut t = AttackTree::new(gate, Node::gate(GateKind::Or, "Goal")).expect("tree");
    t.add_child(t.root(), step, Node::step("Open the debug port"))
        .expect("step");
    for op in [
        Op::AddAttackTree {
            role: Default::default(),
            id: tree,
            tree: t,
            step_feasibility: vec![],
            provenance: who(),
        },
        Op::AddSharedStep {
            id: shared,
            name: "Inject frame".into(),
            provenance: who(),
        },
        Op::AddAttackTree {
            role: Default::default(),
            id: linked_tree,
            tree: AttackTree::new(linked, Node::step("Linked")).expect("tree"),
            step_feasibility: vec![],
            provenance: who(),
        },
        Op::UseSharedStep {
            tree: linked_tree,
            node: linked,
            step: shared,
            provenance: who(),
        },
        Op::AddAttackTree {
            role: TreeRole::Fragment,
            id: fragment,
            tree: AttackTree::new(NodeId::new_v7(), Node::step("Frag")).expect("tree"),
            step_feasibility: vec![],
            provenance: who(),
        },
    ] {
        project.apply(op).expect("setup");
    }
    Fx {
        project,
        tree,
        gate,
        step,
        shared,
        linked_tree,
        linked,
        fragment,
    }
}

fn key(m: &Methodology, k: &str) -> AttackerType {
    m.attacker_type(k).expect("declared attacker type")
}

fn set(target: StepTarget, attacker_type: Option<AttackerType>) -> Op {
    Op::SetStepAttackerType {
        target,
        attacker_type,
        provenance: Provenance::human("bob", 9),
    }
}

/// The attacker type of `node` in `tree`, read through the public API.
fn read_step(p: &Project, tree: TreeId, node: NodeId) -> Option<AttackerType> {
    let t = p.attack_tree_idx(&tree).expect("tree");
    let n = p
        .attack_tree(t)
        .and_then(|a| a.idx_of(&node))
        .expect("node");
    p.step_attacker_type(t, n)
}

fn read_shared(p: &Project, id: SharedStepId) -> Option<AttackerType> {
    let idx = p.shared_step_idx(&id).expect("shared");
    p.shared_step(idx).and_then(|s| s.attacker_type())
}

#[test]
fn a_tree_step_attacker_type_is_set_cleared_and_undone_exactly() {
    let mut fx = fixture();
    let m = iso();
    let target = StepTarget::Step(fx.tree, fx.step);
    let before = fx.project.clone();
    let undo = fx
        .project
        .apply(set(target, Some(key(&m, "insider"))))
        .expect("set");
    assert_eq!(
        read_step(&fx.project, fx.tree, fx.step),
        Some(key(&m, "insider"))
    );
    assert_eq!(undo, set(target, None).with_provenance(who()));
    let mid = fx.project.clone();
    let undo_clear = fx.project.apply(set(target, None)).expect("clear");
    assert_eq!(read_step(&fx.project, fx.tree, fx.step), None);
    fx.project.apply(undo_clear).expect("undo clear");
    assert_eq!(fx.project, mid);
    fx.project.apply(undo).expect("undo set");
    assert_eq!(fx.project, before);
}

#[test]
fn a_shared_step_attacker_type_is_read_through_links_and_undone_exactly() {
    let mut fx = fixture();
    let m = iso();
    let target = StepTarget::Shared(fx.shared);
    let before = fx.project.clone();
    let remote = key(&m, "remote-hacker");
    let undo = fx.project.apply(set(target, Some(remote))).expect("set");
    assert_eq!(read_shared(&fx.project, fx.shared), Some(remote));
    assert_eq!(
        read_step(&fx.project, fx.linked_tree, fx.linked),
        Some(remote)
    );
    let mid = fx.project.clone();
    let undo_clear = fx.project.apply(set(target, None)).expect("clear");
    assert_eq!(read_shared(&fx.project, fx.shared), None);
    fx.project.apply(undo_clear).expect("undo clear");
    assert_eq!(fx.project, mid);
    fx.project.apply(undo).expect("undo set");
    assert_eq!(fx.project, before);
}

#[test]
fn gates_linked_nodes_and_types_past_the_pack_are_refused() {
    let mut fx = fixture();
    let m = iso();
    let insider = Some(key(&m, "insider"));
    assert_eq!(
        fx.project
            .apply(set(StepTarget::Step(fx.tree, fx.gate), insider)),
        Err(ModelError::NotAStep {
            tree: fx.tree,
            node: fx.gate,
        })
    );
    assert_eq!(
        fx.project
            .apply(set(StepTarget::Step(fx.linked_tree, fx.linked), insider)),
        Err(ModelError::NodeUsesSharedStep {
            tree: fx.linked_tree,
            node: fx.linked,
            shared_step: fx.shared,
        })
    );
    // A pack with five attacker types; the ISO pack has four.
    let five = read(&pack(
        r#""attacker_types": [{"key": "a", "label": "A"}, {"key": "b", "label": "B"}, {"key": "c", "label": "C"}, {"key": "d", "label": "D"}, {"key": "e", "label": "E"}],"#,
    ))
    .expect("valid");
    let far = five.attacker_types().nth(4).expect("fifth");
    for target in [
        StepTarget::Step(fx.tree, fx.step),
        StepTarget::Shared(fx.shared),
    ] {
        let before = fx.project.clone();
        assert_eq!(
            fx.project.apply(set(target, Some(far))),
            Err(ModelError::UnknownAttackerType(far))
        );
        assert_eq!(fx.project, before);
    }
}

#[test]
fn a_step_with_an_attacker_type_keeps_its_settings_until_cleared() {
    let mut fx = fixture();
    let m = iso();
    let (tree, step) = (fx.tree, fx.step);
    fx.project
        .apply(set(StepTarget::Step(tree, step), Some(key(&m, "insider"))))
        .expect("set");
    let refused = [
        (
            Op::RemoveTreeNode {
                tree,
                id: step,
                provenance: who(),
            },
            ModelError::NodeIsRated(step),
        ),
        (
            Op::UseSharedStep {
                tree,
                node: step,
                step: fx.shared,
                provenance: who(),
            },
            ModelError::StepIsRated { tree, node: step },
        ),
        (
            Op::UseFragment {
                tree,
                node: step,
                fragment: fx.fragment,
                provenance: who(),
            },
            ModelError::StepIsRated { tree, node: step },
        ),
        (
            Op::SetTreeNodeKind {
                tree,
                id: step,
                gate: Some(GateKind::And),
                provenance: who(),
            },
            ModelError::BareTreeNodeRequired { tree, node: step },
        ),
    ];
    for (op, want) in &refused {
        assert_eq!(fx.project.clone().apply(op.clone()), Err(want.clone()));
    }
    assert!(matches!(
        fx.project.clone().apply(Op::RemoveAttackTree { id: tree }),
        Err(ModelError::AttackTreeHasStepLinks { steps: 1, .. })
    ));
    let mut cleared = fx.project.clone();
    cleared
        .apply(set(StepTarget::Step(tree, step), None))
        .expect("clear");
    for (op, _) in refused {
        cleared.clone().apply(op).expect("free after clearing");
    }

    // The shared step: unlink its only user, then its type blocks removal.
    fx.project
        .apply(Op::UnuseSharedStep {
            tree: fx.linked_tree,
            node: fx.linked,
            provenance: who(),
        })
        .expect("unlink");
    fx.project
        .apply(set(StepTarget::Shared(fx.shared), Some(key(&m, "insider"))))
        .expect("set shared");
    assert_eq!(
        fx.project
            .clone()
            .apply(Op::RemoveSharedStep { id: fx.shared }),
        Err(ModelError::SharedStepIsRated(fx.shared))
    );
    fx.project
        .apply(set(StepTarget::Shared(fx.shared), None))
        .expect("clear shared");
    fx.project
        .apply(Op::RemoveSharedStep { id: fx.shared })
        .expect("free after clearing");
}

/// `RemoveAttackTree`, refused above, succeeds once the step is cleared.
#[test]
fn a_tree_whose_step_is_cleared_can_be_removed() {
    let mut fx = fixture();
    let m = iso();
    let target = StepTarget::Step(fx.tree, fx.step);
    fx.project
        .apply(set(target, Some(key(&m, "insider"))))
        .expect("set");
    fx.project.apply(set(target, None)).expect("clear");
    fx.project
        .apply(Op::RemoveAttackTree { id: fx.tree })
        .expect("free after clearing");
}

/// The fixture with an attacker type on the tree step and on the shared step.
fn typed() -> (Fx, Vec<Op>) {
    let mut fx = fixture();
    let m = iso();
    let ops = vec![
        set(
            StepTarget::Step(fx.tree, fx.step),
            Some(key(&m, "organised-crime")),
        ),
        set(StepTarget::Shared(fx.shared), Some(key(&m, "insider"))),
    ];
    for op in &ops {
        fx.project.apply(op.clone()).expect("set");
    }
    (fx, ops)
}

#[test]
fn snapshots_keep_both_kinds_and_write_nothing_when_unset() {
    let plain = String::from_utf8(common::save(&fixture().project)).expect("utf8");
    assert!(!plain.contains("attacker_type"), "{plain}");
    let (fx, _) = typed();
    let bytes = common::save(&fx.project);
    let text = String::from_utf8(bytes.clone()).expect("utf8");
    assert!(text.contains("\"step_attacker_type\"") && text.contains("\"attacker_type\""));
    let loaded = Project::load(bytes.as_slice(), iso()).expect("load");
    assert_eq!(loaded, fx.project);
    assert_eq!(
        read_step(&loaded, fx.linked_tree, fx.linked),
        Some(key(&iso(), "insider"))
    );
}

#[test]
fn op_logs_keep_both_kinds() {
    let (fx, ops) = typed();
    let mut bytes = Vec::new();
    let mut log = OpLogWriter::create(&mut bytes, iso()).expect("header");
    for op in &ops {
        log.append(op).expect("append");
    }
    drop(log);
    let text = String::from_utf8(bytes.clone()).expect("utf8");
    assert!(text.contains("\"set_step_attacker_type\""), "{text}");
    let read: Vec<Op> = OpLogReader::open(bytes.as_slice(), iso())
        .expect("open")
        .map(|r| r.expect("record").op)
        .collect();
    assert_eq!(read, ops);
    // Replay over the same project with both types cleared.
    let mut base = fx.project.clone();
    for op in &ops {
        base.apply(set(op_target(op), None)).expect("clear");
    }
    assert_ne!(base, fx.project);
    for op in read {
        base.apply(op).expect("replay");
    }
    assert_eq!(base, fx.project);
}

fn op_target(op: &Op) -> StepTarget {
    match op {
        Op::SetStepAttackerType { target, .. } => *target,
        _ => panic!("not an attacker type op"),
    }
}

#[test]
fn workspace_files_keep_both_kinds() {
    let (fx, _) = typed();
    let files = fx.project.to_workspace_files().expect("files");
    let back = Project::from_workspace_files(
        files.iter().map(|f| (f.path.as_str(), f.bytes.as_slice())),
        iso(),
    )
    .expect("read back");
    assert_eq!(back, fx.project);
}

#[test]
fn an_alien_attacker_type_key_is_refused_by_snapshots_and_op_logs() {
    let (fx, ops) = typed();
    let text = String::from_utf8(common::save(&fx.project)).expect("utf8");
    for from in ["\"organised-crime\"", "\"insider\""] {
        assert!(text.contains(from), "{from}");
        let bad = text.replacen(from, "\"alien\"", 1);
        let err = Project::load(bad.as_bytes(), iso()).err();
        assert!(
            matches!(&err, Some(StoreError::UnknownKey { kind: VocabKind::AttackerType, key }) if &**key == "alien"),
            "{from}: {err:?}"
        );
    }
    let mut bytes = Vec::new();
    let mut log = OpLogWriter::create(&mut bytes, iso()).expect("header");
    for op in &ops {
        log.append(op).expect("append");
    }
    drop(log);
    let bad =
        String::from_utf8(bytes)
            .expect("utf8")
            .replacen("\"organised-crime\"", "\"alien\"", 1);
    let err = OpLogReader::open(bad.as_bytes(), iso())
        .expect("open")
        .find_map(Result::err);
    assert!(
        matches!(&err, Some(StoreError::UnknownKey { kind: VocabKind::AttackerType, key }) if &**key == "alien"),
        "{err:?}"
    );
}

// ---------------------------------------------------------------------------
// The attacker profile excludes attacker types (slice 139c)
// ---------------------------------------------------------------------------

/// A tree `root` (OR) over an AND gate `and` (steps `ins_a` insider,
/// `rem_a` remote-hacker), an OR gate `or` (steps `ins_b` insider, `none`
/// untyped), a step `rem_b` (remote-hacker) and a step `link` that uses the
/// shared step `shared` (insider).
struct Px {
    project: Project,
    tree: TreeId,
    and: NodeId,
    or: NodeId,
    root: NodeId,
    ins_a: NodeId,
    rem_a: NodeId,
    ins_b: NodeId,
    none: NodeId,
    rem_b: NodeId,
    link: NodeId,
}

fn profile_fixture() -> Px {
    let m = iso();
    let mut project = Project::new(Arc::clone(&m));
    let ids: Vec<NodeId> = (0..9).map(|_| NodeId::new_v7()).collect();
    let (root, and, or, ins_a, rem_a, ins_b, none, rem_b, link) = (
        ids[0], ids[1], ids[2], ids[3], ids[4], ids[5], ids[6], ids[7], ids[8],
    );
    let (tree, shared) = (TreeId::new_v7(), SharedStepId::new_v7());
    let mut t = AttackTree::new(root, Node::gate(GateKind::Or, "Goal")).expect("tree");
    let r = t.root();
    let a = t
        .add_child(r, and, Node::gate(GateKind::And, "Both"))
        .expect("and");
    let o = t
        .add_child(r, or, Node::gate(GateKind::Or, "Either"))
        .expect("or");
    t.add_child(a, ins_a, Node::step("Insider A"))
        .expect("step");
    t.add_child(a, rem_a, Node::step("Remote A")).expect("step");
    t.add_child(o, ins_b, Node::step("Insider B"))
        .expect("step");
    t.add_child(o, none, Node::step("Untyped")).expect("step");
    t.add_child(r, rem_b, Node::step("Remote B")).expect("step");
    t.add_child(r, link, Node::step("Linked")).expect("step");
    let insider = Some(key(&m, "insider"));
    let remote = Some(key(&m, "remote-hacker"));
    let ops = vec![
        Op::AddAttackTree {
            role: Default::default(),
            id: tree,
            tree: t,
            step_feasibility: vec![],
            provenance: who(),
        },
        Op::AddSharedStep {
            id: shared,
            name: "Inject frame".into(),
            provenance: who(),
        },
        Op::UseSharedStep {
            tree,
            node: link,
            step: shared,
            provenance: who(),
        },
        set(StepTarget::Shared(shared), insider),
        set(StepTarget::Step(tree, ins_a), insider),
        set(StepTarget::Step(tree, ins_b), insider),
        set(StepTarget::Step(tree, rem_a), remote),
        set(StepTarget::Step(tree, rem_b), remote),
    ];
    for op in ops {
        project.apply(op).expect("setup");
    }
    Px {
        project,
        tree,
        and,
        or,
        root,
        ins_a,
        rem_a,
        ins_b,
        none,
        rem_b,
        link,
    }
}

fn filter_op(filter: AttackFilter) -> Op {
    Op::SetAttackFilter {
        filter,
        provenance: who(),
    }
}

fn without_insider(m: &Methodology) -> AttackFilter {
    let mut f = AttackFilter::default();
    f.set_attacker_type_excluded(key(m, "insider"), true);
    f
}

#[test]
fn excluding_insider_excludes_exactly_the_insider_steps() {
    let mut px = profile_fixture();
    let m = iso();
    let insider = key(&m, "insider");
    let undo = px
        .project
        .apply(filter_op(without_insider(&m)))
        .expect("filter");

    // The expected steps, found a second way: by attacker type key.
    let p = &px.project;
    let t = p.attack_tree_idx(&px.tree).expect("tree");
    let tree = p.attack_tree(t).expect("tree");
    let want: Vec<NodeId> = tree
        .iter()
        .filter(|(_, _, node)| node.gate_kind().is_none())
        .filter(|&(n, _, _)| {
            p.step_attacker_type(t, n)
                .and_then(|a| m.attacker_type_key(a))
                == Some("insider")
        })
        .map(|(_, id, _)| id)
        .collect();
    assert_eq!(want.len(), 3);
    for id in [px.ins_a, px.ins_b, px.link] {
        assert!(want.contains(&id));
    }

    let app = p.applicability();
    let steps: Vec<NodeId> = app
        .excluded_nodes()
        .filter(|&(tr, n, _)| tr == px.tree && n != px.and)
        .map(|(_, n, _)| n)
        .collect();
    let mut sorted_want = want.clone();
    sorted_want.sort();
    let mut sorted_steps = steps;
    sorted_steps.sort();
    assert_eq!(sorted_steps, sorted_want);
    for id in &want {
        assert_eq!(
            app.node_reasons(px.tree, *id),
            &[Reason::AttackerType(insider)]
        );
    }
    for id in [px.none, px.rem_a, px.rem_b, px.or, px.root] {
        assert!(!app.is_node_excluded(px.tree, id), "{id:?}");
    }
    assert_eq!(
        app.node_reasons(px.tree, px.and),
        &[Reason::AllPathsExcluded]
    );

    px.project.apply(undo).expect("undo");
    assert_eq!(px.project.applicability().excluded_nodes().count(), 0);
}

#[test]
fn only_an_attacker_type_excluded_is_not_default() {
    let m = iso();
    let insider = key(&m, "insider");
    let f = without_insider(&m);
    assert!(!f.is_default());
    assert!(f.has_excluded_attacker_types());
    assert!(!f.has_excluded_levels());
    assert!(f.is_attacker_type_excluded(insider));
    assert!(!f.allows_attacker_type(insider));
    assert!(f.allows_attacker_type(key(&m, "remote-hacker")));
    assert_eq!(
        f.with_attacker_type_toggled(insider),
        AttackFilter::default()
    );
    assert_eq!(f.with_all_attacker_types(), AttackFilter::default());
    assert!(AttackFilter::default().with_attacker_type_toggled(insider) == f);
}

/// A methodology with 32 attacker types `a0` to `a31`.
fn wide() -> Methodology {
    let entries: Vec<String> = (0..MAX_ATTACKER_TYPES)
        .map(|i| format!(r#"{{"key": "a{i}", "label": "A{i}"}}"#))
        .collect();
    let text = pack(&format!(r#""attacker_types": [{}],"#, entries.join(", ")));
    let def = MethodologyDef::read_pack(text.as_bytes()).expect("def");
    Methodology::new(def).expect("wide")
}

#[test]
fn an_attacker_type_past_the_pack_is_refused_by_the_filter() {
    let w = wide();
    let last = w.attacker_types().nth(31).expect("index 31");
    assert_eq!(last.index(), 31);
    let mut f = AttackFilter::default();
    f.set_attacker_type_excluded(last, true);
    let mut p = profile_fixture().project;
    let before = p.clone();
    assert_eq!(
        p.apply(filter_op(f)),
        Err(ModelError::UnknownAttackerType(last))
    );
    assert_eq!(p, before);
}

fn aegis_json(p: &Project) -> String {
    let files = p.to_workspace_files().expect("files");
    let f = files
        .iter()
        .find(|f| f.path == "aegis.json")
        .expect("aegis.json");
    String::from_utf8(f.bytes.clone()).expect("utf8")
}

#[test]
fn aegis_json_and_snapshots_keep_excluded_attacker_types_sorted() {
    let mut px = profile_fixture();
    let m = iso();
    let plain = aegis_json(&px.project);
    assert!(!plain.contains("excluded_attacker_types"), "{plain}");
    let mut f = without_insider(&m);
    f.set_attacker_type_excluded(key(&m, "vehicle-owner"), true);
    f.set_attacker_type_excluded(key(&m, "organised-crime"), true);
    px.project.apply(filter_op(f)).expect("filter");
    let text = aegis_json(&px.project);
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    assert!(
        compact
            .contains(r#""excluded_attacker_types":["insider","organised-crime","vehicle-owner"]"#),
        "{text}"
    );
    let files = px.project.to_workspace_files().expect("files");
    let back = Project::from_workspace_files(
        files.iter().map(|f| (f.path.as_str(), f.bytes.as_slice())),
        iso(),
    )
    .expect("read back");
    assert_eq!(back, px.project);
    assert_eq!(*back.attack_filter(), f);
    let loaded = Project::load(common::save(&px.project).as_slice(), iso()).expect("load");
    assert_eq!(*loaded.attack_filter(), f);
}

fn decode_filter(m: Arc<Methodology>, keys: &[String]) -> Result<Op, StoreError> {
    let list: Vec<String> = keys.iter().map(|k| format!("\"{k}\"")).collect();
    let line = format!(
        r#"{{"op":"set_attack_filter","filter":{{"excluded_attacker_types":[{}]}}}}"#,
        list.join(",")
    );
    OpCodec::new(m).decode(line.as_bytes())
}

#[test]
fn decoding_refuses_unknown_repeated_and_too_many_attacker_types() {
    let own = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    let ok = decode_filter(iso(), &own(&["remote-hacker", "insider"])).expect("decode");
    let m = iso();
    match ok {
        Op::SetAttackFilter { filter, .. } => {
            assert!(filter.is_attacker_type_excluded(key(&m, "insider")));
            assert!(filter.is_attacker_type_excluded(key(&m, "remote-hacker")));
            assert!(!filter.is_attacker_type_excluded(key(&m, "vehicle-owner")));
        }
        other => panic!("not a filter op: {other:?}"),
    }
    let err = decode_filter(iso(), &own(&["insider", "alien"])).err();
    assert!(
        matches!(&err, Some(StoreError::UnknownKey { kind: VocabKind::AttackerType, key }) if &**key == "alien"),
        "{err:?}"
    );
    let err = decode_filter(iso(), &own(&["insider", "insider"])).err();
    assert!(matches!(err, Some(StoreError::DuplicateEntry)), "{err:?}");
    // 32 distinct keys load; a 33rd distinct key hits the cap.
    let w = Arc::new(wide());
    let mut keys: Vec<String> = (0..MAX_ATTACKER_TYPES).map(|i| format!("a{i}")).collect();
    decode_filter(Arc::clone(&w), &keys).expect("at the cap");
    keys.push("a32".to_owned());
    let err = decode_filter(w, &keys).err();
    assert!(
        matches!(
            err,
            Some(StoreError::LimitExceeded(Limit::AttackerTypes { max: 32 }))
        ),
        "{err:?}"
    );
}

#[test]
fn op_logs_keep_excluded_attacker_types() {
    let px = profile_fixture();
    let m = iso();
    let op = filter_op(without_insider(&m));
    let mut bytes = Vec::new();
    let mut log = OpLogWriter::create(&mut bytes, iso()).expect("header");
    log.append(&op).expect("append");
    drop(log);
    let read: Vec<Op> = OpLogReader::open(bytes.as_slice(), iso())
        .expect("open")
        .map(|r| r.expect("record").op)
        .collect();
    assert_eq!(read, vec![op.clone()]);
    let mut base = px.project.clone();
    for op in read {
        base.apply(op).expect("replay");
    }
    assert_eq!(*base.attack_filter(), without_insider(&m));

    let text = String::from_utf8(bytes).expect("utf8");
    assert!(text.contains("\"insider\""), "{text}");
    let bad = text.replacen("\"insider\"", "\"alien\"", 1);
    let err = OpLogReader::open(bad.as_bytes(), iso())
        .expect("open")
        .find_map(Result::err);
    assert!(
        matches!(&err, Some(StoreError::UnknownKey { kind: VocabKind::AttackerType, key }) if &**key == "alien"),
        "{err:?}"
    );
}

#[test]
fn the_cache_follows_attacker_type_and_filter_changes() {
    let mut px = profile_fixture();
    let m = iso();
    let insider = key(&m, "insider");

    // No attacker type excluded: changing a step's type changes nothing.
    let before = px.project.applicability();
    let mut cache = ProjectEvalCache::new(&px.project);
    px.project
        .apply_cached(
            set(StepTarget::Step(px.tree, px.none), Some(insider)),
            &mut cache,
        )
        .expect("set");
    assert_eq!(px.project.applicability(), before);
    assert_eq!(cache, ProjectEvalCache::new(&px.project));
    px.project
        .apply_cached(set(StepTarget::Step(px.tree, px.none), None), &mut cache)
        .expect("clear");

    // Insider excluded: setting insider on an included step excludes it.
    px.project
        .apply_cached(filter_op(without_insider(&m)), &mut cache)
        .expect("filter");
    assert_eq!(cache, ProjectEvalCache::new(&px.project));
    assert!(
        !px.project
            .applicability()
            .is_node_excluded(px.tree, px.rem_b)
    );
    px.project
        .apply_cached(
            set(StepTarget::Step(px.tree, px.rem_b), Some(insider)),
            &mut cache,
        )
        .expect("set");
    assert!(
        px.project
            .applicability()
            .is_node_excluded(px.tree, px.rem_b)
    );
    assert_eq!(
        px.project.applicability().node_reasons(px.tree, px.rem_b),
        &[Reason::AttackerType(insider)]
    );
    assert_eq!(cache, ProjectEvalCache::new(&px.project));
}
