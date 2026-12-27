//! Golden suite 2.0 (AI-06) is made here, from the analyses that ship with
//! the app: the industry examples, the museum demo and a manual sample.
//! What their authors wrote is the expected answer.
//!
//! `UPDATE_GOLDEN=1 cargo test -p aegis-client --test golden_suite` writes
//! the suite again after an example changed. `AEGIS_WIDE_SUITE=<file>` also
//! writes every question these analyses can answer, for a longer run:
//! `aegis-golden --suite <file> --mode live`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use aegis_client::demo::demo_workspace;
use aegis_client::examples::{EXAMPLES, example_workspace};
use aegis_client::folder::WorkspaceFolder;
use aegis_client::i18n::Language;
use aegis_model::{
    AttackTree, ElementKind, ElementRef, GateKind, ItemRef, Methodology, NodeIdx, Project, TreeIdx,
};
use aegis_server::ai_gateway::AiFeature;
use aegis_server::ai_gateway::prompt::codes;
use aegis_server::golden::{Case, Item, Thresholds};
use aegis_server::golden_harness::{GoldenCase, GoldenSuite, builtin_suite};
use aegis_server::golden_live::{
    Ask, AssetSpec, FlowSpec, InterfaceSpec, ProjectSpec, ThreatSpec, TreeSpec, USABLE_PATH,
    project_of,
};

const SUITE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../aegis-server/data/golden_tara_cases_v2.json"
);

/// Raise it with every change to the cases: approvals count for one version.
const VERSION: &str = "2.2.0";

/// 99% of the facts found and 99% of the delivered facts right.
const NEED: Thresholds = Thresholds {
    recall: 990,
    precision: 990,
    rating_agreement: 0,
};

/// What an analyst may have missed cannot be answered in full: the hidden
/// part is one author's choice, and other ideas can be as good. These are the
/// shares of hidden threats (by asset and category) and hidden damage (by
/// asset) to find again, see `tools/assist-model/RESULTS.md`.
const FIND: Thresholds = Thresholds {
    recall: 650,
    precision: 0,
    rating_agreement: 0,
};

/// Attack paths have no key to compare: almost every question must bring one
/// that the engine accepts.
const USABLE: Thresholds = Thresholds {
    recall: 950,
    ..FIND
};

/// Almost every entry gets its reason. What the reasons are worth, only a
/// reader can say.
const REASONS: Thresholds = Thresholds {
    recall: 950,
    precision: 950,
    ..FIND
};

/// Most entries one request writes reasons for.
const MOST_REASONS: usize = aegis_server::ai_gateway::missed::Missed::ThreatReasons.most(false);

/// Most threats one request drafts.
const MOST_THREATS: usize = aegis_server::ai_gateway::wave1::MAX_DRAFTED_THREATS;

struct Source {
    key: String,
    lang: &'static str,
    project: Project,
}

fn sources() -> Vec<Source> {
    let mut out: Vec<Source> = EXAMPLES
        .iter()
        .map(|e| Source {
            key: e.key.to_owned(),
            lang: "en",
            project: example_workspace(e.key, Language::En)
                .expect("example builds")
                .0
                .project()
                .clone(),
        })
        .collect();
    for (lang, language) in [("en", Language::En), ("ja", Language::Ja)] {
        out.push(Source {
            key: format!("museum-{lang}"),
            lang,
            project: demo_workspace(language).project().clone(),
        });
    }
    let methodology = Arc::new(Methodology::iso21434_r155().expect("methodology"));
    for lang in ["en", "ja"] {
        out.push(Source {
            key: format!("telematics-{lang}"),
            lang,
            project: manual_sample(lang, &methodology),
        });
    }
    out
}

/// Opening a folder locks it, so this opens a copy.
fn manual_sample(lang: &str, methodology: &Arc<Methodology>) -> Project {
    fn copy(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).expect("create");
        for entry in std::fs::read_dir(from).expect("read") {
            let path = entry.expect("entry").path();
            let dest = to.join(path.file_name().expect("name"));
            if path.is_dir() {
                copy(&path, &dest);
            } else {
                std::fs::copy(&path, &dest).expect("copy");
            }
        }
    }
    let from = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../../docs/manual/samples/{lang}/telematics"));
    let dir = std::env::temp_dir().join(format!("aegis-golden-{lang}-{}", std::process::id()));
    copy(&from, &dir);
    let (folder, project) =
        WorkspaceFolder::open(&dir, Arc::clone(methodology)).expect("sample opens");
    drop(folder);
    std::fs::remove_dir_all(&dir).expect("clean up");
    project
}

fn spec(p: &Project) -> ProjectSpec {
    let m = p.methodology();
    let asset_name = |idx| p.asset(idx).expect("asset").name().to_owned();
    ProjectSpec {
        methodology: m.key().to_owned(),
        item: p
            .description(ElementRef::ItemDescription)
            .unwrap_or_default()
            .to_owned(),
        components: p.components().map(|(_, _, c)| c.name().into()).collect(),
        assets: p
            .assets()
            .map(|(_, _, a)| AssetSpec {
                name: a.name().into(),
                component: a
                    .component()
                    .and_then(|c| p.component(c))
                    .map(|c| c.name().into()),
                properties: a
                    .properties()
                    .iter()
                    .map(|q| m.property_key(q).expect("key").into())
                    .collect(),
            })
            .collect(),
        damages: p
            .damage_scenarios()
            .map(|(_, _, d)| d.name().into())
            .collect(),
        threats: p
            .threat_scenarios()
            .map(|(_, _, t)| ThreatSpec {
                name: t.name().into(),
                asset: asset_name(t.asset()),
                category: m.threat_category_key(t.category()).expect("key").into(),
            })
            .collect(),
        controls: p
            .security_controls()
            .map(|(_, _, c)| c.name().into())
            .collect(),
        requirements: p
            .elements(ElementKind::Requirement)
            .map(|(_, e)| e.name().into())
            .collect(),
        ..ProjectSpec::default()
    }
}

/// [`spec`] with all a model reads that looks for what is missing.
fn full(p: &Project) -> ProjectSpec {
    let m = p.methodology();
    let text = |target| p.description(target).unwrap_or_default().to_owned();
    let component = |idx| p.component(idx).expect("component").name().to_owned();
    let about = p
        .components()
        .map(|(_, id, c)| (c.name(), ElementRef::Component(id)))
        .chain(
            p.interfaces()
                .map(|(_, id, i)| (i.name(), ElementRef::Interface(id))),
        )
        .chain(
            p.assets()
                .map(|(_, id, a)| (a.name(), ElementRef::Asset(id))),
        )
        .chain(
            p.threat_scenarios()
                .map(|(_, id, t)| (t.name(), ElementRef::Threat(id))),
        )
        .map(|(name, target)| (name.to_owned(), text(target)))
        .chain(
            p.damage_scenarios()
                .map(|(_, _, d)| (d.name().to_owned(), d.impact_rationale().to_owned())),
        )
        .filter(|(_, text)| !text.is_empty());
    let impacts = p.damage_scenarios().map(|(_, _, d)| {
        let levels = d.impacts().filter_map(|(c, level)| {
            Some((
                m.impact_category_key(c)?.to_owned(),
                m.level_key(c, level?)?.to_owned(),
            ))
        });
        (d.name().to_owned(), levels.collect())
    });
    let trees = p.threat_scenarios().filter_map(|(_, _, t)| {
        let idx = t.attack_tree()?;
        let tree = p.attack_tree(idx)?;
        Some((t.name().to_owned(), branch(p, idx, tree, tree.root())))
    });
    let mut item = text(ElementRef::ItemDescription);
    if item.is_empty() {
        item = text(ElementRef::Project);
    }
    ProjectSpec {
        item,
        scope: text(ElementRef::ItemScope),
        interfaces: p
            .interfaces()
            .map(|(_, _, i)| InterfaceSpec {
                name: i.name().into(),
                component: component(i.component()),
            })
            .collect(),
        flows: p
            .data_flows()
            .map(|(_, _, f)| FlowSpec {
                name: f.name().into(),
                from: component(f.from()),
                to: component(f.to()),
            })
            .collect(),
        assumptions: p.assumptions().map(|(_, _, a)| a.name().into()).collect(),
        about: about.collect(),
        impacts: impacts.collect(),
        trees: trees.collect(),
        controls: Vec::new(),
        requirements: Vec::new(),
        ..spec(p)
    }
}

fn branch(p: &Project, idx: TreeIdx, tree: &AttackTree, at: NodeIdx) -> TreeSpec {
    let node = tree.get(at).expect("node");
    let gate = node.gate_kind().map(|gate| match gate {
        GateKind::Or => "OR",
        GateKind::And => "AND",
        GateKind::SeqAnd => "SEQ",
    });
    let via = match p.step_via(idx, at) {
        Some(ItemRef::Component(id)) => p
            .component_idx(&id)
            .and_then(|c| Some(p.component(c)?.name().to_owned())),
        Some(ItemRef::Interface(id)) => p
            .interface_idx(&id)
            .and_then(|i| Some(p.interface(i)?.name().to_owned())),
        None => None,
    };
    TreeSpec {
        label: node.label().into(),
        gate: gate.map(str::to_owned),
        via: via.unwrap_or_default(),
        children: tree
            .children(at)
            .iter()
            .map(|&child| branch(p, idx, tree, child))
            .collect(),
    }
}

/// Finished analyses with a part taken out, for a model to find it again:
/// every second threat, every second damage scenario with its threats, or
/// one way to carry out a threat. Last, the texts that say why its threats and
/// damage scenarios are there.
fn missed(source: &Source, full: &ProjectSpec, wide: bool) -> Vec<GoldenCase> {
    let mut out = Vec::new();
    let mut add = |feature, what: String, ask, hide: Vec<String>, expected: Vec<String>, need| {
        let about = if hide.is_empty() {
            "The texts of a finished analysis are hidden.".to_owned()
        } else {
            format!("Hidden from a finished analysis: {}.", hide.join("; "))
        };
        let mut case = case(source, feature, &what, about, ask);
        case.project = Some(format!("{}-full", source.key));
        case.hide = hide;
        case.case.expected = items(expected);
        case.thresholds = need;
        out.push(case);
    };
    let p = &source.project;
    for half in 0..2 {
        let gone = || full.threats.iter().skip(half).step_by(2);
        add(
            "missed_threats",
            half.to_string(),
            Ask::MissedThreats,
            gone().map(|t| t.name.clone()).collect(),
            gone()
                .map(|t| format!("{} / {}", t.asset, t.category))
                .collect(),
            FIND,
        );
        let damages: Vec<_> = p.damage_scenarios().skip(half).step_by(2).collect();
        let led = |idx| {
            p.threat_scenarios()
                .filter(move |(_, _, t)| t.damages().contains(&idx))
        };
        // Its threats would give a hidden damage scenario away.
        let threats: BTreeSet<String> = damages
            .iter()
            .flat_map(|&(idx, _, _)| led(idx).map(|(_, _, t)| t.name().to_owned()))
            .collect();
        add(
            "missed_damages",
            half.to_string(),
            Ask::MissedDamages,
            damages
                .iter()
                .map(|(_, _, d)| d.name().to_owned())
                .chain(threats)
                .collect(),
            damages
                .iter()
                .filter_map(|&(idx, _, _)| Some(p.asset(led(idx).next()?.2.asset())?.name().into()))
                .collect(),
            FIND,
        );
    }
    let names = full.threats.iter().map(|t| t.name.clone());
    for (what, ask, names) in [
        ("threats", Ask::MissedThreatReasons, names.collect()),
        ("damages", Ask::MissedDamageReasons, full.damages.clone()),
    ] {
        let mut names: Vec<String> = names;
        names.truncate(MOST_REASONS);
        add(
            "missed_reasons",
            what.to_owned(),
            ask,
            Vec::new(),
            names,
            REASONS,
        );
    }
    let mut paths = 0;
    for (at, threat) in full.threats.iter().enumerate() {
        let Some(tree) = full.trees.get(&threat.name) else {
            continue;
        };
        if tree.gate.as_deref() != Some("OR") || tree.children.len() < 2 {
            continue;
        }
        for (b, branch) in tree.children.iter().enumerate() {
            if wide || (b == 0 && paths < 2) {
                paths += 1;
                add(
                    "missed_paths",
                    format!("{at}-{b}"),
                    Ask::MissedPaths {
                        threat: threat.name.clone(),
                    },
                    vec![branch.label.clone()],
                    vec![USABLE_PATH.to_owned()],
                    USABLE,
                );
            }
        }
    }
    out
}

fn items(keys: impl IntoIterator<Item = String>) -> Vec<Item> {
    keys.into_iter()
        .map(|key| Item { key, rating: None })
        .collect()
}

fn case(source: &Source, feature: &str, what: &str, about: String, ask: Ask) -> GoldenCase {
    GoldenCase {
        id: format!("{feature}-{}-{what}", source.key),
        domain: source.project.methodology().key().to_owned(),
        feature: feature.to_owned(),
        prompt_context: about,
        project: Some(source.key.clone()),
        hide: Vec::new(),
        ask: Some(ask),
        case: Case {
            expected: Vec::new(),
            citable: BTreeSet::new(),
        },
        thresholds: NEED,
    }
}

/// The authors' threats after the first `keep`, by asset and category.
fn threats(source: &Source, spec: &ProjectSpec, keep: usize) -> GoldenCase {
    let pair = |t: &ThreatSpec| format!("{} / {}", t.asset, t.category);
    let kept: BTreeSet<String> = spec.threats[..keep].iter().map(pair).collect();
    let missing: BTreeSet<String> = spec.threats[keep..]
        .iter()
        .map(pair)
        .filter(|p| !kept.contains(p))
        .collect();
    let mut out = case(
        source,
        "threat_suggestions",
        &format!("after-{keep}"),
        format!(
            "{keep} of {} threat scenarios are written.",
            spec.threats.len()
        ),
        Ask::Threats { keep },
    );
    out.case.expected = items(missing);
    out.case.citable = source
        .project
        .assets()
        .filter_map(|(idx, _, _)| source.project.asset_visual_id(idx))
        .collect();
    out
}

fn damage(source: &Source, spec: &ProjectSpec, at: usize) -> GoldenCase {
    let asset = &spec.assets[at];
    let (idx, id, _) = source.project.assets().nth(at).expect("asset");
    let cited = source.project.asset_visual_id(idx).expect("visual id");
    let hint = source
        .project
        .description(ElementRef::Asset(id))
        .unwrap_or_default();
    let mut out = case(
        source,
        "damage_writer",
        &cited.to_lowercase(),
        format!("What an attack on \"{}\" does.", asset.name),
        Ask::Damage {
            asset: asset.name.clone(),
            hint: hint.to_owned(),
        },
    );
    out.case.expected = items([
        format!("{cited} / unrated damage scenario"),
        format!("{cited} / description"),
    ]);
    out.case.citable = BTreeSet::from([cited]);
    out
}

/// Factor and level.
type Ratings = Vec<(String, String)>;

/// Everything the authors rated: impacts of damage scenarios and, where the
/// methodology has them, attack potential factors of tree steps.
fn rated(source: &Source) -> Vec<(String, String, Ratings)> {
    let p = &source.project;
    let m = p.methodology();
    let mut out = Vec::new();
    for (idx, _, d) in p.damage_scenarios() {
        let ratings: Vec<_> = d
            .impacts()
            .filter_map(|(c, level)| {
                Some((
                    m.impact_category_label_for_lang(c, source.lang)?.to_owned(),
                    m.level_label_for_lang(c, level?, source.lang)?.to_owned(),
                ))
            })
            .collect();
        let id = p.damage_scenario_visual_id(idx).expect("id");
        if !ratings.is_empty() {
            out.push((id, d.name().to_owned(), ratings));
        }
    }
    for (tree_idx, _, tree) in p.attack_trees() {
        for (node_idx, _, node) in tree.iter() {
            let ratings: Vec<_> = p
                .step_factors(tree_idx, node_idx)
                .filter_map(|(f, level)| {
                    Some((
                        m.feasibility_factor_label_for_lang(f, source.lang)?
                            .to_owned(),
                        m.factor_level_label_for_lang(f, level, source.lang)?
                            .to_owned(),
                    ))
                })
                .collect();
            if !ratings.is_empty() {
                out.push((
                    format!("step{:02}", out.len()),
                    node.label().to_owned(),
                    ratings,
                ));
            }
        }
    }
    out
}

fn rationale(
    source: &Source,
    (id, subject, ratings): &(String, String, Vec<(String, String)>),
) -> GoldenCase {
    let stated: Vec<String> = ratings.iter().map(|(f, l)| format!("{f}: {l}")).collect();
    let mut out = case(
        source,
        "rating_rationale",
        &id.to_lowercase(),
        format!("Why the authors' ratings fit \"{subject}\"."),
        Ask::Rationale {
            subject: subject.clone(),
            ratings: stated.join("; "),
        },
    );
    out.case.expected = ratings
        .iter()
        .map(|(factor, level)| Item {
            key: factor.clone(),
            rating: Some(level.clone()),
        })
        .collect();
    if !id.starts_with("step") {
        out.case.citable = BTreeSet::from([id.clone()]);
    }
    out.thresholds.rating_agreement = 990;
    out
}

fn summary(source: &Source, spec: &ProjectSpec) -> GoldenCase {
    let mut out = case(
        source,
        "report_summary",
        "all",
        "The whole analysis for a manager, with its six counts.".to_owned(),
        Ask::Summary,
    );
    let phrase = |n: usize, one: &str, many: &str, ja: &str| match (source.lang, n) {
        ("ja", _) => format!("{ja}{n}件"),
        (_, 1) => format!("1 {one}"),
        _ => format!("{n} {many}"),
    };
    let m = source.project.methodology();
    let names = m.element_names_for_lang(source.lang);
    let own = |n: usize, name: &aegis_model::ElementNameDef| {
        phrase(
            n,
            &name.singular.to_lowercase(),
            &name.plural.to_lowercase(),
            &name.plural,
        )
    };
    out.case.expected = items([
        own(spec.components.len(), &names.component),
        own(spec.assets.len(), &names.asset),
        own(spec.damages.len(), &names.damage_scenario),
        own(spec.threats.len(), &names.threat_scenario),
        own(spec.controls.len(), &names.security_control),
        phrase(
            spec.requirements.len(),
            "requirement",
            "requirements",
            "要件",
        ),
    ]);
    out
}

/// The descriptions the authors wrote, those with the most numbers first.
fn texts(source: &Source) -> Vec<&str> {
    let mut out: Vec<&str> = source
        .project
        .descriptions()
        .map(|(_, text, _)| text)
        .filter(|t| (20..=700).contains(&t.chars().count()))
        .collect();
    out.sort_by_key(|t| (std::cmp::Reverse(codes(t).len()), *t));
    out.dedup();
    out
}

fn translation(source: &Source, at: usize, text: &str, to: &str) -> GoldenCase {
    let mut out = case(
        source,
        "translation",
        &format!("{to}-{}", at + 1),
        format!("From {} to {to}, every number and ID kept.", source.lang),
        Ask::Translation {
            text: text.to_owned(),
            to: to.to_owned(),
        },
    );
    out.case.expected = items(codes(text).into_iter().chain([format!("text in {to}")]));
    out
}

const fn other(lang: &str) -> &'static str {
    if lang.len() == 2 && lang.as_bytes()[0] == b'j' {
        "en"
    } else {
        "ja"
    }
}

fn suite(wide: bool) -> GoldenSuite {
    let mut projects = BTreeMap::new();
    let mut cases = Vec::new();
    for source in &sources() {
        let spec = spec(&source.project);
        let sample = source.key.starts_with("telematics");
        let museum = source.key.starts_with("museum");
        let all = spec.threats.len();
        let mut keeps = if wide {
            (0..all).collect()
        } else if museum {
            vec![0, all / 2]
        } else {
            vec![0]
        };
        keeps.retain(|keep| all - keep <= MOST_THREATS);
        // The manual sample declares the integrity of its asset and has no
        // threat against it, so it cannot say which threats are expected.
        if !sample {
            cases.extend(keeps.into_iter().map(|keep| threats(source, &spec, keep)));
            let full = full(&source.project);
            cases.extend(missed(source, &full, wide));
            projects.insert(format!("{}-full", source.key), full);
        }

        let assets = if wide { spec.assets.len() } else { 1 };
        cases.extend((0..assets).map(|at| damage(source, &spec, at)));

        let rated = rated(source);
        let steps = rated.iter().position(|r| r.0.starts_with("step"));
        for (at, one) in rated.iter().enumerate() {
            if wide || at == 0 || Some(at) == steps {
                cases.push(rationale(source, one));
            }
        }
        if !sample {
            cases.push(summary(source, &spec));
        }
        for (at, text) in texts(source).into_iter().enumerate() {
            if wide || at < if museum { 3 } else { 1 } {
                cases.push(translation(source, at, text, other(source.lang)));
            }
            if at == 0 && matches!(&*source.key, "ev-charging" | "smart-lock") {
                let to = if source.key == "smart-lock" {
                    "de"
                } else {
                    "fr"
                };
                cases.push(translation(source, at, text, to));
            }
        }
        // The same analysis while it was still small: other counts, zero and
        // one among them.
        let small = if wide { all } else { 0 };
        for n in 0..small {
            let key = format!("{}-first-{n}", source.key);
            let mut early = spec.clone();
            early.components.truncate(n.max(1));
            early.assets.truncate(n);
            early.assets.iter_mut().for_each(|a| a.component = None);
            early.damages.truncate(n / 2);
            early.threats.clear();
            early.controls.truncate(n + 1);
            early.requirements.truncate(n / 3);
            let project = project_from(&early);
            let source = Source {
                key: key.clone(),
                lang: source.lang,
                project,
            };
            cases.push(summary(&source, &early));
            projects.insert(key, early);
        }
        projects.insert(source.key.clone(), spec);
    }
    GoldenSuite {
        suite_version: VERSION.to_owned(),
        description: "Questions about the analyses that ship with AegisTARA. The expected facts \
                      are what the authors of those analyses wrote. Made by \
                      crates/aegis-client/tests/golden_suite.rs; do not edit by hand."
            .to_owned(),
        projects,
        cases,
    }
}

fn project_from(spec: &ProjectSpec) -> Project {
    spec.build(usize::MAX).expect("project builds")
}

fn json(suite: &GoldenSuite) -> String {
    serde_json::to_string_pretty(suite).expect("json") + "\n"
}

#[test]
fn golden_suite_is_what_the_shipped_analyses_say() {
    if let Ok(path) = std::env::var("AEGIS_WIDE_SUITE") {
        let mut wide = suite(true);
        wide.suite_version = format!("{VERSION}-wide");
        std::fs::write(&path, json(&wide)).expect("write");
        println!("{} cases in {path}", wide.cases.len());
    }
    let suite = suite(false);
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(SUITE, json(&suite)).expect("write");
    }
    let stored = std::fs::read_to_string(SUITE).expect("suite file");
    assert!(
        stored == json(&suite),
        "an example changed: raise VERSION, run this test with UPDATE_GOLDEN=1, then measure again"
    );

    let mut per_feature: BTreeMap<&str, usize> = BTreeMap::new();
    let mut ids = BTreeSet::new();
    for case in &suite.cases {
        *per_feature.entry(&case.feature).or_default() += 1;
        assert!(ids.insert(&case.id), "{} twice", case.id);
        assert!(
            !case.case.expected.is_empty(),
            "{} expects nothing",
            case.id
        );
        project_of(&suite, case).expect("project builds");
    }
    assert_eq!(per_feature.len(), AiFeature::ALL.len());
    assert!(per_feature.values().all(|&n| n >= 8), "{per_feature:?}");
    println!("{} cases: {per_feature:?}", suite.cases.len());
    if std::env::var_os("UPDATE_GOLDEN").is_none() {
        assert_eq!(builtin_suite().expect("builtin"), suite);
    }
}
