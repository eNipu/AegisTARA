//! Integration tests for the public expert TARA golden-set evaluation harness (AI-06, 090).

use aegis_server::ai_gateway::AiFeature;
use aegis_server::golden::{Answer, Gate, Item, Shortfall, Version};
use aegis_server::golden_harness::{
    baseline_reference_answer, builtin_suite, evaluate_suite, first_suite,
};

fn version(prompt: &str, model: &str) -> impl Fn(&str) -> Version {
    move |feature| Version {
        feature: feature.into(),
        prompt: prompt.into(),
        model: model.into(),
    }
}

#[test]
fn builtin_golden_suite_loads_and_passes_reference_check() {
    // Suite 1.0.0 stays readable, to compare with older figures.
    assert_eq!(first_suite().expect("first suite loads").cases.len(), 6);
    let suite = builtin_suite().expect("builtin golden suite loads");
    for feature in AiFeature::ALL {
        let of = suite.cases.iter().filter(|c| c.feature == feature.as_str());
        assert!(of.count() >= 8, "{} has 8 cases", feature.as_str());
    }
    for gc in &suite.cases {
        assert!(!gc.case.expected.is_empty(), "case {} expects", gc.id);
        // Facts are right or wrong. What an analyst may have missed has more
        // good answers than the one that was hidden.
        let need = gc.thresholds;
        assert!(
            need.recall >= 990 && need.precision >= 990 || gc.feature.starts_with("missed_"),
            "case {} needs 99 percent",
            gc.id
        );
    }

    let mut gate = Gate::default();
    let report = evaluate_suite(&suite, version("prompt-v1", "model-a"), &mut gate, |gc| {
        Ok(baseline_reference_answer(gc))
    })
    .expect("evaluation succeeds");

    assert!(report.passed, "reference answers must pass all thresholds");
    assert_eq!(report.cases.len(), suite.cases.len());
    assert!(
        report
            .features
            .iter()
            .all(|f| f.gate_allowed && f.cases >= 8)
    );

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
    let pass = evaluate_suite(&suite, version("prompt-v1", "model-a"), &mut gate, |gc| {
        Ok(baseline_reference_answer(gc))
    })
    .expect("pass run");
    assert!(pass.passed);

    // Next run injects a hallucinated citation on threat_suggestions.
    let fail = evaluate_suite(&suite, version("prompt-v1", "model-a"), &mut gate, |gc| {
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
    let empty_run = evaluate_suite(&suite, version("prompt-v2", "model-b"), &mut gate, |_| {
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
