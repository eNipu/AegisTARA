//! Editable inspector properties and commands (242): the rationale and
//! scaling screens behind the inspector, `text_edit` mapping, whole-element
//! commands, and the Fluent keys they use.

use std::sync::Arc;

use aegis_client::commands::Edit;
use aegis_client::i18n::{Catalog, Language};
use aegis_client::inspector::inspector_view;
use aegis_client::properties::{self, TextField, Value};
use aegis_client::view::Selection;
use aegis_client::workspace::{Origin, Workspace};
use aegis_model::{AssetId, DamageId, Methodology, Op, Provenance, ThreatId};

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
