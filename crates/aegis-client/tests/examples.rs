//! The industry examples: each builds, is complete (every threat has a
//! rated tree and a decision, lint finds nothing), its planned controls
//! lower the risk, and it prints a report.

use aegis_client::examples::{EXAMPLES, example_workspace};
use aegis_client::i18n::Language;
use aegis_client::report::profile::{ReportOptions, ReportProfile};
use aegis_client::report::{ExportKind, ReportContext, esc, export_report_bytes};
use aegis_model::{ElementKind, LintCode, Node, RiskTreatment};

#[test]
fn every_example_has_a_card_in_both_languages() {
    for e in EXAMPLES {
        for lang in [Language::En, Language::Ja] {
            let card = e
                .card(lang)
                .unwrap_or_else(|err| panic!("{}: {err}", e.key));
            assert!(
                !card.title.is_empty() && !card.about.is_empty(),
                "{}",
                e.key
            );
            assert!(!card.industry.is_empty() && !card.methodology.is_empty());
        }
    }
    let mut keys: Vec<_> = EXAMPLES.iter().map(|e| e.key).collect();
    keys.dedup();
    assert_eq!(keys.len(), EXAMPLES.len(), "keys are unique");
}

#[test]
fn every_example_is_complete() {
    for e in EXAMPLES {
        let (ws, name) =
            example_workspace(e.key, Language::En).unwrap_or_else(|err| panic!("{}: {err}", e.key));
        let p = ws.project();
        let key = e.key;
        assert!(!name.is_empty());
        assert!(!ws.can_undo(), "{key}");
        let m = p.methodology();
        let with_attackers = m.attacker_types().len() > 0;
        assert!(p.components().count() >= 5, "{key}: components");
        assert!(p.interfaces().count() >= 5, "{key}: interfaces");
        assert!(p.data_flows().count() >= 4, "{key}: flows");
        assert!(p.trust_boundaries().count() >= 1, "{key}: boundaries");
        assert!(
            p.elements(ElementKind::Function).count() >= 3,
            "{key}: functions"
        );
        assert!(p.assets().count() >= 4, "{key}: assets");
        assert!(p.threat_scenarios().count() >= 6, "{key}: threats");
        assert!(p.elements(ElementKind::Requirement).count() >= 3, "{key}");
        assert!(p.elements(ElementKind::MisuseCase).count() >= 2, "{key}");
        for (_, _, t) in p.threat_scenarios() {
            let what = format!("{key}: {}", t.name());
            assert!(t.attack_tree().is_some(), "{what}: no tree");
            assert!(t.treatment().is_some(), "{what}: no decision");
        }
        for (idx, _, tree) in p.attack_trees() {
            for (node, _, n) in tree.iter() {
                if let Node::Step { .. } = n {
                    let what = format!("{key}: {}", n.label());
                    assert!(p.effective_step_feasibility(idx, node).is_some(), "{what}");
                    assert!(p.step_via(idx, node).is_some(), "{what}");
                    assert!(p.step_attack_type(idx, node).is_some(), "{what}");
                    if with_attackers {
                        assert!(p.step_attacker_type(idx, node).is_some(), "{what}");
                    }
                }
            }
        }
        // A test that got through is part of an example; a gap is not.
        let gaps: Vec<_> = p
            .lint()
            .iter()
            .map(|f| f.code())
            .filter(|code| !matches!(code, LintCode::VerificationFailed { .. }))
            .collect();
        assert_eq!(gaps, [], "{key}");
        // Risk: every threat has one, controls never raise it, and the
        // planned controls lower at least one.
        let mut lowered = 0;
        for (_, id, t) in p.threat_scenarios() {
            let initial = p.evaluate_risk(id).expect("risk").max_risk();
            let residual = p.evaluate_residual_risk(id).expect("residual").max_risk();
            assert!(initial.is_some(), "{key}: {} has no risk", t.name());
            assert!(residual <= initial, "{key}: {}", t.name());
            if residual < initial && t.treatment() == Some(RiskTreatment::Reduce) {
                lowered += 1;
            }
        }
        assert!(
            lowered >= 2,
            "{key}: the planned controls lower {lowered} risks"
        );
    }
}

#[test]
fn every_example_prints_a_report() {
    for e in EXAMPLES {
        let (ws, name) = example_workspace(e.key, Language::En).expect("builds");
        let ctx = ReportContext {
            project: name,
            user: "guest".into(),
            now_ms: 1,
            seq: 0,
            unsaved: false,
            community: false,
        };
        let opts = ReportOptions {
            profile: ReportProfile::default(),
            baseline_project: None,
        };
        let export = |kind| {
            export_report_bytes(&ws, kind, &ctx, &opts, None, true)
                .unwrap_or_else(|err| panic!("{} {kind:?}: {err}", e.key))
        };
        let html = String::from_utf8(export(ExportKind::Report)).expect("text");
        for (_, _, t) in ws.project().threat_scenarios() {
            assert!(html.contains(&esc(t.name())), "{}: {}", e.key, t.name());
        }
        assert!(export(ExportKind::ReportPdf).starts_with(b"%PDF"));
        assert!(export(ExportKind::ReportXlsx).starts_with(b"PK"));
    }
}

#[test]
fn an_unknown_example_is_refused() {
    assert!(example_workspace("no-such-example", Language::En).is_err());
}
