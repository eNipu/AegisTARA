//! Integration tests for Multi-TARA external results (158) and composite projects (159).

use std::collections::BTreeMap;

use aegis_model::multi_tara::{
    BaselinePin, CompositeProject, ExternalResult, ExternalResultKind, ExternalResultRegistry,
    MemberProject, MultiTaraError, NdaScope,
};

const HASH_V1: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const HASH_V2: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

fn pin(source: &str, baseline_id: &str, hash: &str) -> BaselinePin {
    BaselinePin {
        source_project_id: format!("proj-{source}"),
        source_name: format!("{source} TARA"),
        baseline_id: baseline_id.into(),
        baseline_hash: hash.into(),
        methodology_key: "iso21434-r155".into(),
        methodology_digest: "digest-21434-v1".into(),
    }
}

#[test]
fn external_results_pin_diff_and_explicit_update_without_silent_mutation() {
    let mut reg = ExternalResultRegistry::new("iso21434-r155", "digest-21434-v1");
    let p1 = pin("ecu", "v1.0", HASH_V1);

    let mut factors = BTreeMap::new();
    factors.insert("elapsed_time".into(), "months".into());
    let t03 = ExternalResult::new(
        "ECU",
        p1.clone(),
        ExternalResultKind::ThreatFeasibility {
            visual_id: "T03".into(),
            name: "Flash read-out via JTAG".into(),
            feasibility_key: "very_low".into(),
            attack_potential_factors: factors.clone(),
        },
    );
    let cg01 = ExternalResult::new(
        "ECU",
        p1.clone(),
        ExternalResultKind::CybersecurityGoal {
            visual_id: "CG01".into(),
            name: "Protect ECU flash integrity".into(),
        },
    );

    reg.pin_source("ECU", p1.clone(), vec![t03.clone(), cg01.clone()])
        .expect("pin ECU v1");
    assert!(reg.get("ECU:T03").expect("T03 exists").read_only);

    // Prepare newer baseline v2 where T03 feasibility changed and CC01 was added.
    let p2 = pin("ecu", "v2.0", HASH_V2);
    let t03_v2 = ExternalResult::new(
        "ECU",
        p2.clone(),
        ExternalResultKind::ThreatFeasibility {
            visual_id: "T03".into(),
            name: "Flash read-out via JTAG".into(),
            feasibility_key: "low".into(),
            attack_potential_factors: factors,
        },
    );
    let cc01_v2 = ExternalResult::new(
        "ECU",
        p2.clone(),
        ExternalResultKind::CybersecurityClaim {
            visual_id: "CC01".into(),
            name: "JTAG fused in production".into(),
        },
    );

    let diff = reg
        .diff_candidate("ECU", &p2, &[t03_v2.clone(), cc01_v2.clone()])
        .expect("diff succeeds");
    assert!(diff.has_changes());
    assert_eq!(diff.changed, vec!["ECU:T03"]);
    assert_eq!(diff.added, vec!["ECU:CC01"]);
    assert_eq!(diff.removed, vec!["ECU:CG01"]);

    // Registry is still on v1 until explicitly updated!
    assert_eq!(reg.get("ECU:T03").unwrap().pin.baseline_id, "v1.0");
    assert!(reg.get("ECU:CC01").is_none());

    // Explicitly apply pin update.
    reg.apply_pin_update("ECU", p2, vec![t03_v2, cc01_v2])
        .expect("apply update");
    assert_eq!(reg.get("ECU:T03").unwrap().pin.baseline_id, "v2.0");
    assert!(reg.get("ECU:CC01").is_some());
}

#[test]
fn invalid_pin_and_methodology_mismatch_are_rejected() {
    let mut reg = ExternalResultRegistry::new("iso21434-r155", "digest-21434-v1");
    let bad_hash = pin("ecu", "v1", "not-a-sha256");
    assert!(matches!(
        reg.pin_source("ECU", bad_hash, vec![]),
        Err(MultiTaraError::InvalidPin(_))
    ));

    let mut wrong_pack = pin("ecu", "v1", HASH_V1);
    wrong_pack.methodology_key = "eu-cra".into();
    assert!(matches!(
        reg.pin_source("ECU", wrong_pack, vec![]),
        Err(MultiTaraError::MethodologyMismatch { .. })
    ));
}

#[test]
fn composite_project_merges_members_and_enforces_nda_redaction() {
    let mut composite =
        CompositeProject::new("Vehicle Platform TARA", "iso21434-r155", "digest-21434-v1");

    let mut supplier_factors = BTreeMap::new();
    supplier_factors.insert("expertise".into(), "expert".into());
    let ecu_pin = pin("ecu", "v1.0", HASH_V1);
    let ecu_threat = ExternalResult::new(
        "ECU",
        ecu_pin.clone(),
        ExternalResultKind::ThreatFeasibility {
            visual_id: "T03".into(),
            name: "ECU firmware tamper".into(),
            feasibility_key: "very_low".into(),
            attack_potential_factors: supplier_factors.clone(),
        },
    );
    composite
        .add_member(MemberProject {
            alias: "ECU".into(),
            pin: ecu_pin,
            nda: NdaScope::SummaryOnly,
            results: vec![ecu_threat],
        })
        .expect("add supplier ECU member");

    let gw_pin = pin("gateway", "v1.2", HASH_V2);
    let gw_threat = ExternalResult::new(
        "GW",
        gw_pin.clone(),
        ExternalResultKind::ThreatFeasibility {
            visual_id: "T01".into(),
            name: "Gateway routing spoof".into(),
            feasibility_key: "medium".into(),
            attack_potential_factors: supplier_factors,
        },
    );
    let gw_goal = ExternalResult::new(
        "GW",
        gw_pin.clone(),
        ExternalResultKind::CybersecurityGoal {
            visual_id: "CG02".into(),
            name: "Isolate safety CAN domain".into(),
        },
    );
    composite
        .add_member(MemberProject {
            alias: "GW".into(),
            pin: gw_pin,
            nda: NdaScope::FullElements,
            results: vec![gw_threat, gw_goal],
        })
        .expect("add gateway member");

    let summary = composite.summary();
    assert_eq!(summary.member_count, 2);
    assert_eq!(summary.visible_threats, 2);
    assert_eq!(summary.visible_goals, 1);
    assert_eq!(summary.redacted_members, 1);

    let visible = composite.visible_results();
    let ecu_view = visible
        .iter()
        .find(|r| r.external_id == "ECU:T03")
        .expect("ECU:T03 visible");
    let gw_view = visible
        .iter()
        .find(|r| r.external_id == "GW:T01")
        .expect("GW:T01 visible");

    // Supplier ECU under SummaryOnly NDA has attack_potential_factors redacted.
    match &ecu_view.kind {
        ExternalResultKind::ThreatFeasibility {
            feasibility_key,
            attack_potential_factors,
            ..
        } => {
            assert_eq!(feasibility_key, "very_low");
            assert!(attack_potential_factors.is_empty());
        }
        other => panic!("unexpected kind: {other:?}"),
    }

    // Internal GW under FullElements retains full factor breakdown.
    match &gw_view.kind {
        ExternalResultKind::ThreatFeasibility {
            attack_potential_factors,
            ..
        } => {
            assert_eq!(
                attack_potential_factors
                    .get("expertise")
                    .map(String::as_str),
                Some("expert")
            );
        }
        other => panic!("unexpected kind: {other:?}"),
    }
}
