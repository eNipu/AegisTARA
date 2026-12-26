//! The demo project "Midnight at the Museum" is complete, and its switches
//! change the risks the way the demo script says.

use std::collections::BTreeMap;

use aegis_client::commands::Edit;
use aegis_client::demo::{demo_name, demo_workspace};
use aegis_client::folder::WorkspaceFolder;
use aegis_client::i18n::Language;
use aegis_client::report::profile::{ReportLanguage, ReportOptions, ReportProfile};
use aegis_client::report::{ExportKind, ReportContext, esc, export_report_bytes};
use aegis_client::workspace::Workspace;
use aegis_model::{ControlStatus, LintCode, Methodology, Node, Project, RiskTreatment, TreeRole};

const LANGUAGES: [Language; 2] = [Language::En, Language::Ja];

fn risk(p: &Project, name: &str, residual: bool) -> String {
    let (_, id, _) = p
        .threat_scenarios()
        .find(|(_, _, t)| t.name() == name)
        .unwrap_or_else(|| panic!("no threat {name}"));
    let risk = if residual {
        p.evaluate_residual_risk(id)
    } else {
        p.evaluate_risk(id)
    };
    let level = risk.expect("evaluates").max_risk().expect("a risk");
    p.methodology()
        .risk_level_key(level)
        .expect("key")
        .to_owned()
}

fn run(ws: &mut Workspace, edit: &Edit) {
    let ops = edit.to_ops(ws.project(), "guest", 2).expect("edit");
    let mut p = ws.project().clone();
    for op in ops {
        p.apply(op).expect("applies");
    }
    *ws = Workspace::new(p, 0);
}

fn control(p: &Project, name: &str) -> aegis_model::ControlId {
    p.security_controls()
        .find(|(_, _, c)| c.name() == name)
        .unwrap_or_else(|| panic!("no control {name}"))
        .1
}

fn set_control(ws: &mut Workspace, name: &str, status: ControlStatus) {
    let control = control(ws.project(), name);
    run(ws, &Edit::SetControlStatus { control, status });
}

#[test]
fn every_threat_has_a_complete_tree_and_nothing_is_left_open() {
    for lang in LANGUAGES {
        let ws = demo_workspace(lang);
        let p = ws.project();
        assert_eq!(p.methodology().key(), "eu-cra");
        assert!(!ws.can_undo());
        assert_eq!(p.threat_scenarios().count(), 12, "{lang:?}");
        for (_, _, t) in p.threat_scenarios() {
            assert!(t.attack_tree().is_some(), "{}: no tree", t.name());
            assert!(t.treatment().is_some(), "{}: no decision", t.name());
        }
        for (idx, id, tree) in p.attack_trees() {
            let mut steps = 0;
            for (node, _, n) in tree.iter() {
                if let Node::Step { .. } = n {
                    steps += 1;
                    let label = n.label();
                    assert!(p.effective_step_feasibility(idx, node).is_some(), "{label}");
                    assert!(p.step_via(idx, node).is_some(), "{label}");
                    assert!(p.step_attack_type(idx, node).is_some(), "{label}");
                    assert!(p.step_attacker_type(idx, node).is_some(), "{label}");
                }
            }
            assert!(steps >= 2, "{id:?} has {steps} steps");
        }
        // One test got through and waits for the retest: it is part of the
        // story, and the only thing the problems list shows.
        let findings: Vec<_> = p.lint().iter().map(|f| f.code()).collect();
        assert!(
            matches!(findings[..], [LintCode::VerificationFailed { verification }]
            if p.element(verification).is_some_and(|e| e.name().contains(match lang {
                Language::Ja => "昨年",
                _ => "last year",
            }))),
            "{lang:?}: {findings:?}"
        );
    }
}

#[test]
fn the_demo_uses_every_kind_of_gate_decision_and_block() {
    let ws = demo_workspace(Language::En);
    let p = ws.project();
    for wanted in [
        RiskTreatment::Avoid,
        RiskTreatment::Reduce,
        RiskTreatment::Share,
        RiskTreatment::Retain,
    ] {
        let found = p
            .threat_scenarios()
            .any(|(_, _, t)| t.treatment() == Some(wanted));
        assert!(found, "{wanted:?}");
    }
    let gates: std::collections::BTreeSet<_> = p
        .attack_trees()
        .flat_map(|(_, _, t)| t.iter().map(|(_, _, n)| n.clone()).collect::<Vec<_>>())
        .filter_map(|n| match n {
            Node::Gate { kind, .. } => Some(format!("{kind:?}")),
            Node::Step { .. } => None,
        })
        .collect();
    assert_eq!(gates.len(), 3, "{gates:?}");
    let fragments = p
        .attack_trees()
        .filter(|(i, _, _)| p.attack_tree_role(*i) == Some(TreeRole::Fragment))
        .count();
    assert_eq!(fragments, 1);
    assert_eq!(p.shared_steps().count(), 1);
}

/// Before the work of the three weeks most threats are high or critical;
/// after it none is above medium.
#[test]
fn the_planned_controls_bring_every_risk_down() {
    for lang in LANGUAGES {
        let ws = demo_workspace(lang);
        let p = ws.project();
        let mut counts: BTreeMap<(bool, String), usize> = BTreeMap::new();
        for (_, _, t) in p.threat_scenarios() {
            for residual in [false, true] {
                let level = risk(p, t.name(), residual);
                *counts.entry((residual, level)).or_default() += 1;
            }
        }
        let shown: Vec<_> = counts
            .iter()
            .map(|((residual, level), n)| (*residual, level.as_str(), *n))
            .collect();
        assert_eq!(
            shown,
            [
                (false, "critical", 4),
                (false, "high", 5),
                (false, "low", 1),
                (false, "medium", 2),
                (true, "low", 3),
                (true, "medium", 9),
            ],
            "{lang:?}"
        );
    }
}

/// The twist: one guard can be bought.
#[test]
fn a_bribed_guard_brings_the_danger_back_until_two_people_hold_the_key() {
    let mut ws = demo_workspace(Language::En);
    let key = "The emergency key opens the case";
    let alarm = "The alarm never reaches the security desk";
    assert_eq!(risk(ws.project(), key, true), "medium");
    let assumption = ws
        .project()
        .assumptions()
        .find(|(_, _, a)| a.name() == "The night guards can be trusted")
        .expect("assumption")
        .1;
    run(
        &mut ws,
        &Edit::SetAssumptionHolds {
            assumption,
            holds: false,
        },
    );
    assert_eq!(risk(ws.project(), key, true), "critical");
    assert_eq!(risk(ws.project(), alarm, true), "critical");
    let reserve = "The emergency key needs two people";
    set_control(&mut ws, reserve, ControlStatus::Planned);
    assert_eq!(risk(ws.project(), key, true), "medium");
    assert_eq!(risk(ws.project(), alarm, true), "medium");
}

/// The tour manager asks for Bluetooth keys.
#[test]
fn touring_mode_needs_the_paired_courier_key() {
    let mut ws = demo_workspace(Language::En);
    let unlock = "The crew sends a forged unlock command";
    assert_eq!(risk(ws.project(), unlock, true), "medium");
    let condition = ws
        .project()
        .conditions()
        .find(|(_, _, c)| c.name() == "Touring mode")
        .expect("condition")
        .1;
    run(
        &mut ws,
        &Edit::SetConditionPresent {
            condition,
            present: true,
        },
    );
    assert_eq!(risk(ws.project(), unlock, true), "critical");
    let paired = "Courier key paired at the museum";
    set_control(&mut ws, paired, ControlStatus::Planned);
    assert_eq!(risk(ws.project(), unlock, true), "medium");
}

#[test]
fn the_japanese_demo_has_no_english_names_left() {
    let ws = demo_workspace(Language::Ja);
    let p = ws.project();
    let names = p
        .threat_scenarios()
        .map(|(_, _, t)| t.name().to_owned())
        .chain(p.security_controls().map(|(_, _, c)| c.name().to_owned()))
        .chain(p.components().map(|(_, _, c)| c.name().to_owned()))
        .chain(p.attack_trees().flat_map(|(_, _, t)| {
            t.iter()
                .map(|(_, _, n)| n.label().to_owned())
                .collect::<Vec<_>>()
        }));
    for name in names {
        assert!(
            name.chars().any(|c| ('\u{3040}'..='\u{9fff}').contains(&c)),
            "{name}"
        );
    }
    assert_eq!(demo_name(Language::Ja), "真夜中の美術館");
}

#[test]
fn the_demo_saves_as_a_folder_and_opens_again() {
    let dir = std::env::temp_dir().join(format!("aegis-demo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let ws = demo_workspace(Language::En);
    drop(WorkspaceFolder::create(&dir, ws.project()).expect("create"));
    // Whatever was open before, the folder opens with its own rules.
    let other = std::sync::Arc::new(Methodology::iso21434_r155().expect("builtin"));
    let (folder, back) = WorkspaceFolder::open(&dir, other).expect("open");
    assert_eq!(back, *ws.project());
    drop(folder);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn both_languages_print_a_full_report() {
    for lang in LANGUAGES {
        let ws = demo_workspace(lang);
        let ctx = ReportContext {
            project: demo_name(lang).into(),
            user: "guest".into(),
            now_ms: 1,
            seq: 0,
            unsaved: false,
            community: false,
        };
        let opts = ReportOptions {
            profile: ReportProfile {
                language: match lang {
                    Language::Ja => ReportLanguage::Japanese,
                    _ => ReportLanguage::English,
                },
                ..ReportProfile::default()
            },
            baseline_project: None,
        };
        let export = |kind| {
            export_report_bytes(&ws, kind, &ctx, &opts, None, true)
                .unwrap_or_else(|e| panic!("{lang:?} {kind:?}: {e}"))
        };
        let html = String::from_utf8(export(ExportKind::Report)).expect("text");
        for (_, _, t) in ws.project().threat_scenarios() {
            assert!(html.contains(&esc(t.name())), "{lang:?}: {}", t.name());
        }
        assert!(export(ExportKind::ReportPdf).starts_with(b"%PDF"));
        assert!(export(ExportKind::ReportXlsx).starts_with(b"PK"));
    }
}

/// The same twist on the what-if page: nothing is written until it is applied.
#[test]
fn the_what_if_page_plays_the_twist() {
    use aegis_client::what_if::{Pick, choices, preview};
    let ws = demo_workspace(Language::En);
    let all = choices(&ws);
    let state = |name: &str| {
        all.iter()
            .find(|c| c.name.ends_with(name))
            .unwrap_or_else(|| panic!("no choice {name}"))
    };
    let guards = state("The night guards can be trusted");
    let Pick::Assumption(id, true) = guards.current else {
        panic!("{:?}", guards.current);
    };
    let bribed = Pick::Assumption(id, false);
    assert!(guards.offers(bribed) && !guards.offers(guards.current));
    let moved = |picks: &[Pick]| -> Vec<(String, String)> {
        let edits: Vec<_> = picks.iter().map(|p| p.edit()).collect();
        preview(&ws, &edits, "guest", 2)
            .expect("previews")
            .changes
            .into_iter()
            .map(|c| (c.name, c.residual.1.expect("rated").label))
            .collect()
    };
    assert_eq!(
        moved(&[bribed]),
        [
            (
                "T01 · The alarm never reaches the security desk".to_owned(),
                "Critical".to_owned()
            ),
            (
                "T09 · The emergency key opens the case".to_owned(),
                "Critical".to_owned()
            ),
        ]
    );
    let reserve = state("The emergency key needs two people");
    let Pick::Control(control, _) = reserve.current else {
        panic!("{:?}", reserve.current);
    };
    let fixed = moved(&[bribed, Pick::Control(control, ControlStatus::Planned)]);
    assert!(fixed.iter().all(|(_, risk)| risk == "Medium"), "{fixed:?}");
}
