//! Integration tests for the public expert TARA golden-set evaluation harness (AI-06, 090).

use aegis_server::golden::{Answer, Gate, Item, Shortfall, Version};
use aegis_server::golden_harness::{baseline_reference_answer, builtin_suite, evaluate_suite};

#[test]
fn builtin_golden_suite_loads_and_passes_reference_check() {
    let suite = builtin_suite().expect("builtin golden suite loads");
    assert!(
        suite.cases.len() >= 6,
        "suite covers at least 6 public TARA cases"
    );
    for gc in &suite.cases {
        assert!(
            !gc.case.expected.is_empty(),
            "case {} has expected items",
            gc.id
        );
        assert!(
            !gc.case.citable.is_empty(),
            "case {} has citable refs",
            gc.id
        );
    }

    let mut gate = Gate::default();
    let report = evaluate_suite(&suite, "prompt-v1", "model-a", &mut gate, |gc| {
        Ok(baseline_reference_answer(gc))
    })
    .expect("evaluation succeeds");

    assert!(report.passed, "reference answers must pass all thresholds");
    assert_eq!(report.cases.len(), suite.cases.len());
    assert!(report.features.iter().all(|f| f.gate_allowed));

    // Exact (feature, prompt, model) version is unlocked; changed prompt or model is blocked.
    assert!(gate.allows(&Version {
        feature: "threat_suggestions".into(),
        prompt: "prompt-v1".into(),
        model: "model-a".into(),
    }));
    assert!(!gate.allows(&Version {
        feature: "threat_suggestions".into(),
        prompt: "prompt-v2".into(),
        model: "model-a".into(),
    }));
    assert!(!gate.allows(&Version {
        feature: "threat_suggestions".into(),
        prompt: "prompt-v1".into(),
        model: "model-b".into(),
    }));
}

#[test]
fn fabricated_citation_or_low_recall_fails_and_withdraws_gate() {
    let suite = builtin_suite().expect("builtin golden suite loads");
    let mut gate = Gate::default();

    // First pass unlocks the gate.
    let pass = evaluate_suite(&suite, "prompt-v1", "model-a", &mut gate, |gc| {
        Ok(baseline_reference_answer(gc))
    })
    .expect("pass run");
    assert!(pass.passed);

    // Next run injects a hallucinated citation on threat_suggestions.
    let fail = evaluate_suite(&suite, "prompt-v1", "model-a", &mut gate, |gc| {
        let mut ans = baseline_reference_answer(gc);
        if gc.feature == "threat_suggestions" {
            ans.citations.push("UN-R155-99.99.99".into());
        }
        Ok(ans)
    })
    .expect("fail run");

    assert!(!fail.passed);
    let threat_feat = fail
        .features
        .iter()
        .find(|f| f.feature == "threat_suggestions")
        .expect("threat_suggestions feature report");
    assert!(!threat_feat.gate_allowed);
    assert!(threat_feat.shortfalls.contains(&Shortfall::Citations));
    assert!(!gate.allows(&Version {
        feature: "threat_suggestions".into(),
        prompt: "prompt-v1".into(),
        model: "model-a".into(),
    }));

    // Empty/wrong items fail recall and precision.
    let empty_run = evaluate_suite(&suite, "prompt-v2", "model-b", &mut gate, |_| {
        Ok(Answer {
            items: vec![Item {
                key: "Completely Unrelated Threat".into(),
                rating: Some("low".into()),
            }],
            citations: Vec::new(),
        })
    })
    .expect("empty run");
    assert!(!empty_run.passed);
    assert!(
        empty_run
            .features
            .iter()
            .all(|f| f.shortfalls.contains(&Shortfall::Recall))
    );
}
