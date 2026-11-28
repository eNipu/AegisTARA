//! Attacker types in methodology packs (APL-07, slice 139a) and on attack
//! steps and shared steps (slice 139b).

mod common;

use std::sync::Arc;

use aegis_model::{
    AttackTree, AttackerType, GateKind, Limit, MAX_ATTACKER_TYPES, Methodology, MethodologyError,
    ModelError, Node, NodeId, Op, OpLogReader, OpLogWriter, PackError, Project, Provenance,
    SharedStepId, StepTarget, StoreError, TreeId, TreeRole, VocabKind,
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
    let m = Methodology::eu_cra().expect("built-in");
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
