use std::sync::Arc;

use aegis_client::explorer::Owner;
use aegis_client::i18n::{Catalog, Language};
use aegis_client::relations::RelationKey;
use aegis_client::sample::sample_ops;
use aegis_client::table::{LinkChip, tree_table_columns, tree_table_rows};
use aegis_client::view::{ColumnKind, Selection};
use aegis_client::workspace::Workspace;
use aegis_model::{
    AttackTree, ConditionId, ControlId, ElementId, ElementRef, GateKind, Methodology, Node, NodeId,
    Op, Project, Provenance, StepTarget, TreeId, TreeRole,
};

const ISO_KEYS: [&str; 16] = [
    "id",
    "name",
    "initial-factor-elapsed-time",
    "initial-factor-expertise",
    "initial-factor-knowledge",
    "initial-factor-window-of-opportunity",
    "initial-factor-equipment",
    "initial-feasibility",
    "residual-factor-elapsed-time",
    "residual-factor-expertise",
    "residual-factor-knowledge",
    "residual-factor-window-of-opportunity",
    "residual-factor-equipment",
    "residual-feasibility",
    "conditions",
    "comment",
];

#[test]
fn iso_sample_uses_pack_order_and_localized_labels() {
    let methodology = Arc::new(Methodology::iso21434_r155().expect("ISO pack"));
    let mut project = Project::new(Arc::clone(&methodology));
    for op in sample_ops(&methodology, "demo", 1).expect("ISO sample") {
        project.apply(op).expect("sample operation");
    }
    let ws = Workspace::new(project, 0);

    for (language, stage_headings, ratings) in [
        (
            Language::En,
            ["Initial · ET", "Residual · ET"],
            ["High", "Low"],
        ),
        (
            Language::Ja,
            ["初期 · 経過時", "残留 · 経過時"],
            ["高い", "低い"],
        ),
    ] {
        let catalog = Catalog::load(language);
        let columns = tree_table_columns(&methodology, &catalog);
        assert_eq!(
            columns.iter().map(|c| c.key.as_str()).collect::<Vec<_>>(),
            ISO_KEYS
        );
        assert!(columns.iter().all(|c| c.visible));
        assert_eq!(
            [columns[2].heading.as_str(), columns[8].heading.as_str()],
            stage_headings
        );
        assert!(
            columns[2..14]
                .iter()
                .all(|c| c.kind == ColumnKind::Computed)
        );
        assert_eq!(
            columns[14].kind,
            ColumnKind::Links(RelationKey::TREE_CONDITIONS)
        );
        if language == Language::En {
            assert_eq!(columns[3].heading, "Initial · EXP");
            assert_eq!(columns[2].tooltip, "Initial · Elapsed time");
        } else {
            assert_eq!(columns[2].tooltip, "初期 · 経過時間");
            assert_eq!(columns[7].heading, "初期 · 攻撃実現可能性");
        }

        let rows = tree_table_rows(&ws, Owner::Project, &columns, &catalog);
        assert_eq!(rows.len(), 1);
        let cells = &rows[0].cells;
        assert_eq!(cells[0].text, "AT00");
        assert_eq!(cells[1].text, "Execute a forged remote command");
        assert_eq!([cells[7].text.as_str(), cells[13].text.as_str()], ratings);
    }
}

#[test]
fn cra_uses_only_fixed_columns() {
    let ws = Workspace::new(
        Project::new(Arc::new(Methodology::eu_cra().expect("CRA pack"))),
        0,
    );
    let columns = tree_table_columns(ws.project().methodology(), &Catalog::load(Language::En));
    assert_eq!(
        columns.iter().map(|c| c.key.as_str()).collect::<Vec<_>>(),
        [
            "id",
            "name",
            "initial-feasibility",
            "residual-feasibility",
            "conditions",
            "comment"
        ]
    );
    assert_eq!(columns[2].heading, "Initial · Likelihood");
    assert_eq!(columns[3].heading, "Residual · Likelihood");
    assert_eq!(columns[2].kind, ColumnKind::Computed);
    assert_eq!(columns[3].kind, ColumnKind::Computed);
}

#[test]
fn stage_factors_follow_the_winner_and_respect_scope_and_conditions() {
    let m = Arc::new(Methodology::iso21434_r155().expect("ISO pack"));
    let mut project = Project::new(Arc::clone(&m));
    let p = Provenance::human("fixture", 1);
    let (id, fragment) = (TreeId::new_v7(), TreeId::new_v7());
    let (fast, reference, slow) = (NodeId::new_v7(), NodeId::new_v7(), NodeId::new_v7());
    let mut tree =
        AttackTree::new(NodeId::new_v7(), Node::gate(GateKind::Or, "Compare paths")).expect("root");
    tree.add_child(tree.root(), fast, Node::step("Fast path"))
        .expect("fast step");
    tree.add_child(tree.root(), reference, Node::step("Fragment path"))
        .expect("reference step");
    let control = ControlId::new_v7();
    let condition = ConditionId::new_v7();
    let element = ElementRef::Tree(id);
    for op in [
        Op::AddAttackTree {
            role: TreeRole::Threat,
            id,
            tree,
            step_feasibility: vec![],
            provenance: p.clone(),
        },
        Op::AddAttackTree {
            role: TreeRole::Fragment,
            id: fragment,
            tree: AttackTree::new(slow, Node::step("Slow path")).expect("fragment"),
            step_feasibility: vec![],
            provenance: p.clone(),
        },
        Op::UseFragment {
            tree: id,
            node: reference,
            fragment,
            provenance: p.clone(),
        },
        Op::AddSecurityControl {
            id: control,
            name: "Slow the fast path".into(),
            provenance: p.clone(),
        },
        Op::SetStepMitigation {
            tree: id,
            node: fast,
            control,
            feasibility: m.feasibility_level("very-low"),
            provenance: p.clone(),
        },
        Op::AddCondition {
            id: condition,
            name: "Diagnostics enabled".into(),
            description: "".into(),
            present: true,
            provenance: p.clone(),
        },
        Op::NeedCondition {
            element,
            condition,
            provenance: p.clone(),
        },
        Op::SetDescription {
            target: element,
            text: "Compare both paths.".into(),
            provenance: p.clone(),
        },
        Op::SetDescriptionTranslation {
            target: element,
            lang: "ja".into(),
            text: "両方の経路を比較する。".into(),
            provenance: p.clone(),
        },
    ] {
        project.apply(op).expect("fixture operation");
    }
    // The fast path scores 0 (High), then is capped at Very low. The fragment
    // scores 17 (Medium) in both modes and wins only after the cap.
    for (tree, node, elapsed) in [(id, fast, "le-1d"), (fragment, slow, "le-6m")] {
        for (factor, level) in [
            ("elapsed-time", elapsed),
            ("expertise", "layman"),
            ("knowledge", "public"),
            ("window-of-opportunity", "unlimited"),
            ("equipment", "standard"),
        ] {
            let factor = m.feasibility_factor(factor).expect("fixture factor");
            project
                .apply(Op::SetStepFactor {
                    target: StepTarget::Step(tree, node),
                    factor,
                    level: Some(m.factor_level(factor, level).expect("fixture level")),
                    provenance: p.clone(),
                })
                .expect("rate step");
        }
    }

    let ws = Workspace::new(project.clone(), 0);
    let en = Catalog::load(Language::En);
    let columns = tree_table_columns(&m, &en);
    let rows = tree_table_rows(&ws, Owner::Project, &columns, &en);
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!(row.target, Some(Selection::Tree(id)));
    assert!(!row.excluded);
    assert_eq!(row.cells[2].text, "<= 1 day");
    assert_eq!(row.cells[7].text, "High");
    assert_eq!(row.cells[8].text, "<= 6 months");
    assert_eq!(row.cells[13].text, "Medium");
    assert_eq!(
        row.cells[14].chips,
        [LinkChip {
            target: Selection::Condition(condition),
            visual_id: "CF00".into(),
            label: "Diagnostics enabled".into(),
        }]
    );
    assert_eq!(row.cells[15].text, "Compare both paths.");
    assert!(tree_table_rows(&ws, Owner::System(ElementId::new_v7()), &columns, &en).is_empty());

    let ja = Catalog::load(Language::Ja);
    let reduced = [columns[15].clone(), columns[1].clone()];
    let rows = tree_table_rows(&ws, Owner::Unassigned, &reduced, &ja);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].cells.len(), 2);
    assert_eq!(rows[0].cells[0].text, "両方の経路を比較する。");
    assert_eq!(rows[0].cells[1].text, "Compare paths");

    project
        .apply(Op::SetConditionPresent {
            id: condition,
            present: false,
            provenance: p,
        })
        .expect("disable condition");
    let ws = Workspace::new(project, 0);
    let rows = tree_table_rows(&ws, Owner::Project, &columns, &en);
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!(row.target, Some(Selection::Tree(id)));
    assert!(row.excluded);
    assert_eq!(
        row.excluded_reason.as_deref(),
        Some("Needs CF00 Diagnostics enabled (off)")
    );
    assert!(row.cells[2..14].iter().all(|cell| cell.text == "not rated"));
}
