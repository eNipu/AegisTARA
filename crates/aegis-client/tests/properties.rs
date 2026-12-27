//! Editable inspector properties and commands (242): the rationale and
//! scaling screens behind the inspector, `text_edit` mapping, whole-element
//! commands, and the Fluent keys they use.

use std::sync::Arc;

use aegis_client::commands::Edit;
use aegis_client::explorer::Owner;
use aegis_client::grid;
use aegis_client::i18n::{Catalog, Language};
use aegis_client::inspector::inspector_view;
use aegis_client::properties::{self, TextField, Value};
use aegis_client::relations::{RelationKey, relation};
use aegis_client::view::{Selection, TableId};
use aegis_client::workspace::{Origin, Workspace};
use aegis_model::{
    AssetId, ComponentId, DamageId, Methodology, NodeId, Op, Project, Provenance, RiskTreatment,
    ThreatId,
};

fn prov() -> Provenance {
    Provenance::human("tester", 1_792_956_600_000)
}

/// A workspace with one asset, one rated damage scenario, and one threat
/// linked to it with rationale and scaling set (FND-09, FND-10).
fn fixture() -> (Workspace, DamageId, ThreatId) {
    let m = Arc::new(Methodology::iso21434_r155().expect("builtin"));
    let integrity = m.property("integrity").expect("integrity");
    let authenticity = m.property("authenticity").expect("authenticity");
    let safety = m
        .impact_category("safety")
        .or_else(|| m.impact_category("safety-health"))
        .expect("safety");
    let severe = m.level(safety, "severe").expect("severe");
    let spoofing = m.threat_category("spoofing").expect("spoofing");

    let mut ws = Workspace::empty(Arc::clone(&m));
    let asset = AssetId::new_v7();
    let damage = DamageId::new_v7();
    let threat = ThreatId::new_v7();
    ws.apply(
        vec![
            Op::AddAsset {
                id: asset,
                name: "Brake command".into(),
                properties: [integrity, authenticity].into_iter().collect(),
                provenance: prov(),
            },
            Op::AddDamageScenario {
                id: damage,
                name: "Unintended braking".into(),
                impacts: vec![(safety, severe)],
                provenance: prov(),
            },
            Op::SetImpactRationale {
                damage,
                text: "loss of braking".into(),
                provenance: prov(),
            },
            Op::AddThreatScenario {
                id: threat,
                name: "Inject brake message".into(),
                asset,
                category: spoofing,
                catalog_refs: Vec::new(),
                damages: vec![damage],
                provenance: prov(),
            },
            Op::SetFeasibilityRationale {
                threat,
                text: "no authentication on the bus".into(),
                provenance: prov(),
            },
            Op::SetDamageLinkRationale {
                threat,
                damage,
                text: "directly commands the actuator".into(),
                provenance: prov(),
            },
            Op::SetThreatScaling {
                threat,
                scales: Some(true),
                reason: "one exploit covers the fleet".into(),
                provenance: prov(),
            },
        ],
        Origin::Edit,
    )
    .expect("fixture ops");
    (ws, damage, threat)
}

const PROPERTY_KEYS: &[&str] = &[
    "inspector-edit",
    "inspector-properties",
    "inspector-actions",
    "property-name",
    "property-unset",
    "property-part-of",
    "property-status",
    "property-limits",
    "property-limit-add",
    "property-leads-to",
    "property-scaling-reason",
    "property-gate",
    "gate-or",
    "gate-and",
    "gate-seq",
    "property-add-text",
    "property-remove",
    "property-duplicate",
    "property-copy-suffix",
    "property-add-interface",
    "property-new-interface",
    "property-new-threat",
    "property-new-tree",
    "property-reviewed",
    "property-unshare",
    "property-make-shared",
    "property-make-fragment",
    "property-branch",
    "property-gate-above",
    "property-new-step",
    "property-new-gate",
    "cmd-import-document",
    "cmd-import-document-tip",
    "doc-import-no-selection",
    "doc-import-unsupported",
    "doc-import-read-failed",
    "doc-import-failed",
    "doc-import-done",
    "doc-import-scanned",
    // Base keys the module also reads.
    "description",
    "rationale",
    "feasibility-rationale",
    "feasibility",
    "attack-type",
    "attacker-type",
    "category",
    "treatment",
    "scales",
    "yes",
    "no",
    "kind",
    "properties",
    "condition-present",
    "assumption-holds",
    "shared-step",
    "grid-apply",
    "app-settings-cancel",
];

#[test]
fn all_property_fluent_keys_resolve_in_every_language() {
    for language in [Language::En, Language::Ja, Language::Pseudo] {
        let catalog = Catalog::load(language);
        for &key in PROPERTY_KEYS {
            let text = catalog.tr(key);
            assert!(
                !text.starts_with('['),
                "{language:?} missing Fluent key {key}: {text}"
            );
        }
        for &key in &[
            "inspector-properties",
            "inspector-actions",
            "cmd-import-document",
        ] {
            let text = catalog.tr(key);
            if language == Language::Pseudo {
                assert!(text.starts_with('⟦'), "pseudo must be localized: {key}");
            }
        }
    }
}

#[test]
fn damage_properties_expose_editable_impact_ratings_and_rationale() {
    let (ws, damage, _) = fixture();
    let catalog = Catalog::load(Language::En);
    let props = properties::properties(ws.project(), Selection::Damage(damage), &catalog);

    let name = props
        .iter()
        .find(|p| p.key == "property-name")
        .expect("name property");
    assert!(matches!(
        &name.value,
        Value::Text {
            field: TextField::Name,
            ..
        }
    ));

    let impact = props
        .iter()
        .find(|p| p.key.starts_with("impact-"))
        .expect("impact choice");
    let Value::Choice(items) = &impact.value else {
        panic!("impact must be a choice, got {:?}", impact.value);
    };
    assert!(
        items.iter().any(|i| i.on),
        "the rated level must be marked on: {:?}",
        items
    );

    let rationale = props
        .iter()
        .find(|p| p.key == "rationale")
        .expect("rationale property");
    let Value::Text { text, field, long } = &rationale.value else {
        panic!("rationale must be text, got {:?}", rationale.value);
    };
    assert_eq!(text, "loss of braking");
    assert_eq!(*field, TextField::ImpactRationale);
    assert!(*long);
}

#[test]
fn threat_properties_expose_feasibility_rationale_scaling_and_damage_links() {
    let (ws, damage, threat) = fixture();
    let catalog = Catalog::load(Language::En);
    let props = properties::properties(ws.project(), Selection::Threat(threat), &catalog);

    let feas = props
        .iter()
        .find(|p| p.key == "feasibility-rationale")
        .expect("feasibility rationale");
    let Value::Text { text, field, .. } = &feas.value else {
        panic!("feasibility rationale must be text");
    };
    assert_eq!(text, "no authentication on the bus");
    assert_eq!(*field, TextField::FeasibilityRationale);

    let scales = props
        .iter()
        .find(|p| p.key == "scales")
        .expect("scales choice");
    let Value::Choice(items) = &scales.value else {
        panic!("scales must be a choice");
    };
    // not set, yes, no: "yes" (index 1) is on.
    assert_eq!(items.len(), 3);
    assert!(items[1].on && !items[0].on && !items[2].on);

    let reason = props
        .iter()
        .find(|p| p.key == "property-scaling-reason")
        .expect("scaling reason shown once scales is rated");
    let Value::Text { text, field, .. } = &reason.value else {
        panic!("scaling reason must be text");
    };
    assert_eq!(text, "one exploit covers the fleet");
    assert_eq!(*field, TextField::ScalingReason);

    let link = props
        .iter()
        .find(|p| matches!(&p.value, Value::Text { field: TextField::DamageRationale(id), .. } if *id == damage))
        .expect("per-damage rationale");
    let Value::Text { text, .. } = &link.value else {
        unreachable!()
    };
    assert_eq!(text, "directly commands the actuator");
    assert!(
        link.label.contains("Unintended braking"),
        "the link names its damage: {}",
        link.label
    );
}

#[test]
fn text_edit_maps_each_field_to_its_edit() {
    let (ws, damage, threat) = fixture();
    let p = ws.project();

    assert_eq!(
        properties::text_edit(
            p,
            Selection::Damage(damage),
            TextField::ImpactRationale,
            "why"
        ),
        Some(Edit::SetImpactRationale {
            damage,
            text: "why".to_owned()
        })
    );
    assert_eq!(
        properties::text_edit(
            p,
            Selection::Threat(threat),
            TextField::FeasibilityRationale,
            "why"
        ),
        Some(Edit::SetFeasibilityRationale {
            threat,
            text: "why".to_owned()
        })
    );
    assert_eq!(
        properties::text_edit(
            p,
            Selection::Threat(threat),
            TextField::DamageRationale(damage),
            "why"
        ),
        Some(Edit::SetDamageLinkRationale {
            threat,
            damage,
            text: "why".to_owned()
        })
    );
    assert_eq!(
        properties::text_edit(
            p,
            Selection::Threat(threat),
            TextField::ScalingReason,
            "fleet"
        ),
        Some(Edit::SetThreatScaling {
            threat,
            scales: Some(true),
            reason: "fleet".to_owned()
        })
    );
    assert_eq!(
        properties::text_edit(
            p,
            Selection::Damage(damage),
            TextField::Name,
            "  New name  "
        ),
        Some(Edit::RenameDamage {
            damage,
            name: "New name".to_owned()
        })
    );
    // A field that does not belong to the selection resolves to nothing.
    assert_eq!(
        properties::text_edit(p, Selection::Damage(damage), TextField::ScalingReason, "x"),
        None
    );
}

#[test]
fn commands_offer_duplicate_and_remove_with_edits() {
    let (ws, damage, threat) = fixture();
    let catalog = Catalog::load(Language::En);
    let p = ws.project();

    let cmds = properties::commands(p, Selection::Damage(damage), &catalog);
    let dup = cmds
        .iter()
        .find(|c| c.key == "property-duplicate")
        .expect("duplicate command");
    assert!(matches!(&dup.edit, Edit::DuplicateDamage { source, .. } if *source == damage));
    assert!(dup.then.is_some(), "duplicate selects the copy");
    let rm = cmds
        .iter()
        .find(|c| c.key == "property-remove")
        .expect("remove command");
    assert!(matches!(&rm.edit, Edit::RemoveDamage { damage: d } if *d == damage));
    assert!(rm.removes);

    let threat_cmds = properties::commands(p, Selection::Threat(threat), &catalog);
    assert!(
        threat_cmds.iter().any(|c| c.key == "property-new-tree"),
        "a threat without a tree offers to create one: {:?}",
        threat_cmds.iter().map(|c| c.key).collect::<Vec<_>>()
    );
}

#[test]
fn inspector_view_carries_properties() {
    let (ws, _, threat) = fixture();
    let catalog = Catalog::load(Language::En);
    let view = inspector_view(&ws, Selection::Threat(threat), &catalog).expect("view");
    assert!(!view.properties.is_empty());
    assert!(
        view.properties
            .iter()
            .any(|p| p.key == "feasibility-rationale")
    );
    // Two builds of the same selection are equal: properties carry no fresh IDs.
    let again = inspector_view(&ws, Selection::Threat(threat), &catalog).expect("view again");
    assert_eq!(view, again);
}

/// Applies `edit` as the window does.
fn run(p: &mut Project, edit: &Edit) {
    for op in edit.to_ops(p, "tester", 1_792_956_600_000).expect("ops") {
        p.apply(op).expect("applied");
    }
}

/// The English words with those of the project's methodology, as on screen.
fn words(p: &Project) -> Catalog {
    let catalog = Catalog::load(Language::En);
    catalog.speak(p.methodology());
    catalog
}

/// Presses the + of a table and returns the new row.
fn add_row(p: &mut Project, table: TableId, name: &str) -> Selection {
    let (edit, new) = grid::add_row_edit(p, table, Owner::Project, name).expect("a row");
    run(p, &edit);
    new
}

/// Presses the action `key` of the inspector and returns what it selects.
fn press(p: &mut Project, sel: Selection, key: &str) -> Selection {
    let cmds = properties::commands(p, sel, &words(p));
    let cmd = cmds.into_iter().find(|c| c.key == key).expect("the action");
    run(p, &cmd.edit);
    cmd.then.expect("a new element")
}

/// Chooses `option` in the inspector's property labelled `label`.
fn choose(p: &mut Project, sel: Selection, label: &str, option: &str) {
    let all = properties::properties(p, sel, &words(p));
    let labels: Vec<_> = all.iter().map(|x| x.label.clone()).collect();
    let found = all.into_iter().find(|x| x.label == label);
    let Some(Value::Choice(items) | Value::Toggles(items)) = found.map(|x| x.value) else {
        panic!("no choice {label:?} in {labels:?}");
    };
    let labels: Vec<_> = items.iter().map(|i| i.label.clone()).collect();
    let Some(item) = items.into_iter().find(|i| i.label == option) else {
        panic!("no {option:?} in {labels:?}");
    };
    run(p, &item.edit);
}

/// Links two elements in the inspector's Relations.
fn link(p: &mut Project, key: RelationKey, from: Selection, to: Selection) {
    let link = relation(key).and_then(|r| r.link).expect("can be linked");
    run(p, &link(from, to).expect("fits"));
}

/// The section "Your first analysis" of the manual, with nothing but what the
/// window offers.
#[test]
fn the_first_analysis_of_the_manual_can_be_made_in_the_window() {
    let mut p = Project::new(Arc::new(Methodology::eu_cra().expect("builtin")));
    let p = &mut p;
    let lock = ComponentId::new_v7();
    let edit = Edit::AddSystemComponent {
        id: lock,
        name: "Lock controller".into(),
        system: None,
    };
    run(p, &edit);
    let lock = Selection::Component(lock);

    // Two assets, so that the threat has to be about the right one.
    add_row(p, TableId::Assets, "Opening record");
    let asset = add_row(p, TableId::Assets, "Unlock command");
    choose(p, asset, "Properties", "Authenticity");
    link(p, RelationKey::ASSET_COMPONENT, asset, lock);
    let harm = add_row(p, TableId::Damage, "A stranger opens the door");
    choose(p, harm, "Financial and material", "Severe");

    let threat = press(p, asset, "property-new-threat");
    let Selection::Threat(id) = threat else {
        panic!("the new threat is selected");
    };
    let about = p.threat_scenario(p.threat_scenario_idx(&id).expect("threat"));
    let about = about.and_then(|t| p.asset(t.asset())).expect("asset");
    assert_eq!(about.name(), "Unlock command");
    link(p, RelationKey::THREAT_DAMAGES, threat, harm);

    let Selection::Tree(tree) = press(p, threat, "property-new-tree") else {
        panic!("the new tree is selected");
    };
    let root = p
        .attack_tree_idx(&tree)
        .and_then(|i| p.attack_tree(i))
        .and_then(|t| t.id_of(t.root()))
        .expect("root");
    let node = NodeId::new_v7();
    let edit = Edit::AddTreeChild {
        tree,
        parent: root,
        id: node,
        gate: None,
        label: "Replay a recorded command".into(),
    };
    run(p, &edit);
    let step = Selection::TreeNode(tree, node);
    choose(p, step, "Likelihood", "High");
    let before = p.evaluate_risk(id).expect("rated").max_risk();
    assert_eq!(before, p.evaluate_residual_risk(id).expect("r").max_risk());

    // A control counts where the step goes through what it protects and the
    // attack is of a kind it limits.
    link(p, RelationKey::STEP_VIA, step, lock);
    choose(p, step, "Attack type", "Wireless proximity");
    let control = add_row(p, TableId::Controls, "Commands that work once");
    link(p, RelationKey::CONTROL_TARGETS, control, lock);
    choose(
        p,
        control,
        "Limit another attack type",
        "Wireless proximity",
    );
    // Until its level is chosen the limit changes nothing.
    let limited = p.evaluate_residual_risk(id).expect("rated").max_risk();
    assert_eq!(limited, before);
    choose(p, control, "Limits \"Wireless proximity\" to", "Very low");
    let after = p.evaluate_residual_risk(id).expect("rated").max_risk();
    assert!(after < before, "{after:?} is not below {before:?}");

    choose(p, threat, "Treatment", "Reduce");
    let t = p.threat_scenario(p.threat_scenario_idx(&id).expect("threat"));
    assert_eq!(t.expect("t").treatment(), Some(RiskTreatment::Reduce));
}
