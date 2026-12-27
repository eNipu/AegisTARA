//! Golden runs against a real model (AI-06): every case goes through the same
//! [`AiGateway`] calls that serve users, so prompt, constraint, check and
//! retry are the ones measured.
//!
//! An answer is scored by what it does to the project: the returned ops are
//! applied and the facts are read back from the project, not from the
//! model's text. A refused answer delivers nothing and counts as missing.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::sync::{Arc, OnceLock};

use aegis_auth::AuthError;
use aegis_auth::http::{HttpClient, HttpRequest, HttpResponse};
use aegis_model::{
    AssetId, AssumptionId, AttackTree, ComponentId, ControlId, DamageId, DataFlowId, ElementId,
    ElementKind, ElementRef, GateKind, InterfaceId, ItemRef, Methodology, Node, NodeId, NodeIdx,
    Op, Project, PropertySet, Provenance, StepTarget, ThreatId, TreeId, TreeRole,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use crate::access::Access;
use crate::ai_gateway::audit::{AiAuditRetention, AiDecision};
use crate::ai_gateway::context::build_context;
use crate::ai_gateway::missed::{Missed, propose_missed};
use crate::ai_gateway::prompt::{Language, codes, spelled};
use crate::ai_gateway::translate::translate_element_description;
use crate::ai_gateway::wave1::{
    EngineCounts, draft_damage_scenario, draft_rating_rationale, draft_report_summary,
    suggest_threats,
};
use crate::ai_gateway::{
    AiFeature, AiGateway, AiGatewayError, AiRequest, GatewayKey, PolicyRule, ProjectClassification,
    ProviderInput, golden_version,
};
use crate::auth::Principal;
use crate::golden::{Answer, Item};
use crate::golden_harness::{GoldenCase, GoldenSuite};
use crate::ids::ProjectId;

/// What a case asks the gateway.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Ask {
    /// The threats that are still missing when the project has only its first
    /// `keep` ones.
    Threats {
        /// Number of threats the project keeps.
        keep: usize,
    },
    /// A damage scenario for one asset.
    Damage {
        /// Name of the asset.
        asset: String,
        /// The analyst's hint; may be empty.
        #[serde(default)]
        hint: String,
    },
    /// Why ratings fit their subject.
    Rationale {
        /// What was rated.
        subject: String,
        /// The ratings as the app sends them.
        ratings: String,
    },
    /// The report summary.
    Summary,
    /// A description in another language.
    Translation {
        /// The description.
        text: String,
        /// Language tag to translate to.
        to: String,
    },
    /// The threats the project lacks, in the model's opinion.
    MissedThreats,
    /// The damage scenarios the project lacks, in the model's opinion.
    MissedDamages,
    /// Other ways to carry out a threat.
    MissedPaths {
        /// Name of the threat.
        threat: String,
    },
    /// The reasons of the threats, as if their author had written none.
    MissedThreatReasons,
    /// The reasons of the damage scenarios.
    MissedDamageReasons,
}

/// The item of an answer that proposes a way through an attack tree which the
/// engine accepts.
pub const USABLE_PATH: &str = "a usable path";

/// A project in the words of its author. Elements are referred to by name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectSpec {
    /// Key of a built-in methodology.
    pub methodology: String,
    /// What the item is.
    pub item: String,
    /// Component names.
    pub components: Vec<String>,
    /// Assets.
    pub assets: Vec<AssetSpec>,
    /// Damage scenario names.
    pub damages: Vec<String>,
    /// Threat scenarios.
    pub threats: Vec<ThreatSpec>,
    /// Security control names.
    #[serde(default)]
    pub controls: Vec<String>,
    /// Requirement names.
    #[serde(default)]
    pub requirements: Vec<String>,
    /// What the analysis covers.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub scope: String,
    /// Interfaces.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub interfaces: Vec<InterfaceSpec>,
    /// Data flows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flows: Vec<FlowSpec>,
    /// Assumptions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub assumptions: Vec<String>,
    /// Descriptions of components, interfaces, assets and threats, by name.
    /// The reason of a damage scenario is for the judge of a hidden one only.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub about: BTreeMap<String, String>,
    /// Level keys by impact category key, by damage scenario name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub impacts: BTreeMap<String, BTreeMap<String, String>>,
    /// Attack trees by threat name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub trees: BTreeMap<String, TreeSpec>,
}

/// One interface of a [`ProjectSpec`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InterfaceSpec {
    /// Its name.
    pub name: String,
    /// The component that has it.
    pub component: String,
}

/// One data flow of a [`ProjectSpec`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FlowSpec {
    /// Its name.
    pub name: String,
    /// The component it leaves.
    pub from: String,
    /// The component it reaches.
    pub to: String,
}

/// An attack tree or a part of one: a gate with children, or a step.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TreeSpec {
    /// Text of the node.
    pub label: String,
    /// `OR`, `AND` or `SEQ`; none for a step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gate: Option<String>,
    /// The component or interface a step goes through.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub via: String,
    /// The children of a gate.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<TreeSpec>,
}

impl TreeSpec {
    fn node(&self) -> Result<Node, String> {
        Ok(match self.gate.as_deref() {
            Some("OR") => Node::gate(GateKind::Or, &*self.label),
            Some("AND") => Node::gate(GateKind::And, &*self.label),
            Some("SEQ") => Node::gate(GateKind::SeqAnd, &*self.label),
            Some(other) => return Err(format!("no gate {other}")),
            None => Node::step(&*self.label),
        })
    }

    /// Adds the children of this node below `at`; collects where steps go.
    fn grow(
        &self,
        tree: &mut AttackTree,
        at: NodeIdx,
        vias: &mut Vec<(NodeId, String)>,
    ) -> Result<(), String> {
        for child in &self.children {
            let id = NodeId::new_v7();
            let idx = tree
                .add_child(at, id, child.node()?)
                .map_err(|e| e.to_string())?;
            if !child.via.is_empty() {
                vias.push((id, child.via.clone()));
            }
            child.grow(tree, idx, vias)?;
        }
        Ok(())
    }
}

/// One asset of a [`ProjectSpec`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssetSpec {
    /// Its name.
    pub name: String,
    /// The component that holds it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component: Option<String>,
    /// Keys of its security properties.
    pub properties: Vec<String>,
}

/// One threat scenario of a [`ProjectSpec`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThreatSpec {
    /// Its name.
    pub name: String,
    /// The threatened asset.
    pub asset: String,
    /// Key of its category.
    pub category: String,
}

impl ProjectSpec {
    /// This analysis as if its author had not thought of `hidden`: threat
    /// scenarios, damage scenarios and first-level branches of attack trees.
    /// The texts about the threats go too, since they retell those branches.
    #[must_use]
    pub fn without(&self, hidden: &[String]) -> Self {
        let mut out = self.clone();
        for threat in &self.threats {
            out.about.remove(&threat.name);
        }
        out.damages.retain(|name| !hidden.contains(name));
        out.threats.retain(|t| !hidden.contains(&t.name));
        for tree in out.trees.values_mut() {
            tree.children
                .retain(|branch| !hidden.contains(&branch.label));
        }
        out
    }

    /// Builds the project with its first `threats` threat scenarios.
    ///
    /// # Errors
    ///
    /// When a name or key is unknown or the engine refuses an element.
    pub fn build(&self, threats: usize) -> Result<Project, String> {
        let m = match &*self.methodology {
            "iso21434-r155" => Methodology::iso21434_r155(),
            "eu-cra" => Methodology::eu_cra(),
            "stride-services-cloud" => Methodology::stride_services_cloud(),
            other => return Err(format!("no built-in methodology {other}")),
        }
        .map_err(|e| e.to_string())?;
        let m = Arc::new(m);
        let provenance = Provenance::human("golden-suite", 0);
        let mut ops = Vec::new();
        if !self.item.is_empty() {
            ops.push(Op::SetDescription {
                target: ElementRef::ItemDescription,
                text: Arc::from(&*self.item),
                provenance: provenance.clone(),
            });
        }
        if !self.scope.is_empty() {
            ops.push(Op::SetDescription {
                target: ElementRef::ItemScope,
                text: Arc::from(&*self.scope),
                provenance: provenance.clone(),
            });
        }
        let mut described: Vec<(&str, ElementRef)> = Vec::new();
        let mut components = HashMap::new();
        for name in &self.components {
            let id = ComponentId::new_v7();
            components.insert(&**name, id);
            described.push((name, ElementRef::Component(id)));
            ops.push(Op::AddComponent {
                id,
                name: Arc::from(&**name),
                parent: None,
                provenance: provenance.clone(),
            });
        }
        let mut places: HashMap<&str, ItemRef> = components
            .iter()
            .map(|(name, id)| (*name, ItemRef::Component(*id)))
            .collect();
        let component = |name: &str| {
            components
                .get(name)
                .copied()
                .ok_or_else(|| format!("no component {name}"))
        };
        for interface in &self.interfaces {
            let id = InterfaceId::new_v7();
            places.insert(&interface.name, ItemRef::Interface(id));
            described.push((&interface.name, ElementRef::Interface(id)));
            ops.push(Op::AddInterface {
                id,
                name: Arc::from(&*interface.name),
                component: component(&interface.component)?,
                kind: m.interface_kinds().next().ok_or("no interface kind")?,
                provenance: provenance.clone(),
            });
        }
        for flow in &self.flows {
            ops.push(Op::AddDataFlow {
                id: DataFlowId::new_v7(),
                name: Arc::from(&*flow.name),
                from: component(&flow.from)?,
                to: component(&flow.to)?,
                interface: None,
                provenance: provenance.clone(),
            });
        }
        for name in &self.assumptions {
            ops.push(Op::AddAssumption {
                id: AssumptionId::new_v7(),
                name: Arc::from(&**name),
                holds: true,
                provenance: provenance.clone(),
            });
        }
        let mut assets = HashMap::new();
        for asset in &self.assets {
            let id = AssetId::new_v7();
            assets.insert(&*asset.name, id);
            described.push((&asset.name, ElementRef::Asset(id)));
            let mut properties = PropertySet::empty();
            for key in &asset.properties {
                properties = properties.with(
                    m.property(key)
                        .ok_or_else(|| format!("no property {key}"))?,
                );
            }
            ops.push(Op::AddAsset {
                id,
                name: Arc::from(&*asset.name),
                properties,
                provenance: provenance.clone(),
            });
            if let Some(name) = &asset.component {
                ops.push(Op::SetAssetComponent {
                    asset: id,
                    component: Some(component(name)?),
                    provenance: provenance.clone(),
                });
            }
        }
        for name in &self.damages {
            let mut impacts = Vec::new();
            for (category, level) in self.impacts.get(name).into_iter().flatten() {
                let category = m
                    .impact_category(category)
                    .ok_or_else(|| format!("no impact category {category}"))?;
                let level = m
                    .level(category, level)
                    .ok_or_else(|| format!("no impact level {level}"))?;
                impacts.push((category, level));
            }
            ops.push(Op::AddDamageScenario {
                id: DamageId::new_v7(),
                name: Arc::from(&**name),
                impacts,
                provenance: provenance.clone(),
            });
        }
        for threat in self.threats.iter().take(threats) {
            let id = ThreatId::new_v7();
            described.push((&threat.name, ElementRef::Threat(id)));
            ops.push(Op::AddThreatScenario {
                id,
                name: Arc::from(&*threat.name),
                asset: *assets
                    .get(&*threat.asset)
                    .ok_or_else(|| format!("no asset {}", threat.asset))?,
                category: m
                    .threat_category(&threat.category)
                    .ok_or_else(|| format!("no category {}", threat.category))?,
                catalog_refs: Vec::new(),
                damages: Vec::new(),
                provenance: provenance.clone(),
            });
            let Some(spec) = self.trees.get(&threat.name) else {
                continue;
            };
            let (tree_id, root) = (TreeId::new_v7(), NodeId::new_v7());
            let mut tree = AttackTree::new(root, spec.node()?).map_err(|e| e.to_string())?;
            let (top, mut vias) = (tree.root(), Vec::new());
            spec.grow(&mut tree, top, &mut vias)?;
            ops.push(Op::AddAttackTree {
                role: TreeRole::default(),
                id: tree_id,
                tree,
                step_feasibility: Vec::new(),
                provenance: provenance.clone(),
            });
            ops.push(Op::SetThreatAttackTree {
                threat: id,
                tree: Some(tree_id),
                provenance: provenance.clone(),
            });
            for (node, via) in vias {
                let via = places.get(&*via).ok_or_else(|| format!("no place {via}"))?;
                ops.push(Op::SetStepVia {
                    target: StepTarget::Step(tree_id, node),
                    via: Some(*via),
                    provenance: provenance.clone(),
                });
            }
        }
        for (name, target) in described {
            if let Some(text) = self.about.get(name) {
                ops.push(Op::SetDescription {
                    target,
                    text: Arc::from(&**text),
                    provenance: provenance.clone(),
                });
            }
        }
        for name in &self.controls {
            ops.push(Op::AddSecurityControl {
                id: ControlId::new_v7(),
                name: Arc::from(&**name),
                provenance: provenance.clone(),
            });
        }
        for name in &self.requirements {
            ops.push(Op::AddElement {
                id: ElementId::new_v7(),
                kind: ElementKind::Requirement,
                name: Arc::from(&**name),
                provenance: provenance.clone(),
            });
        }
        let mut project = Project::new(m);
        apply(&mut project, ops)?;
        Ok(project)
    }
}

fn apply(project: &mut Project, ops: impl IntoIterator<Item = Op>) -> Result<(), String> {
    for op in ops {
        project.apply(op).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// What one case delivered.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseRun {
    /// The facts, for [`crate::golden::score`].
    pub answer: Answer,
    /// The wording, for a person to read.
    pub draft: String,
    /// Why nothing was delivered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
}

fn refused(why: String) -> CaseRun {
    CaseRun {
        refused: Some(why),
        ..CaseRun::default()
    }
}

/// A run over a suite.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LiveRun {
    /// What each case delivered, by case ID.
    pub cases: BTreeMap<String, CaseRun>,
    /// Why answers were refused, first tries included.
    pub refused_answers: Vec<String>,
}

/// Asks the model of `provider` every case of `suite`, `parallel` at a time.
///
/// # Errors
///
/// When a case has no project or question, or when the provider fails on
/// every case, which says nothing about the model. One case it fails on, or
/// whose answers are refused, is a result: it delivered nothing.
pub async fn run_suite<H: HttpClient>(
    suite: &GoldenSuite,
    http: H,
    provider: &ProviderInput,
    parallel: usize,
) -> Result<LiveRun, String> {
    let admin = Arc::new(Principal::admin("aegis-golden"));
    let key = GatewayKey::generate().map_err(|e| e.to_string())?;
    let measured = AiFeature::ALL.map(|f| golden_version(f, &provider.summary()));
    let gateway = AiGateway::new(http, key, AiAuditRetention::default())
        .with_golden_gate(measured.into_iter().collect());
    let gateway = Arc::new(gateway);
    let setup = || -> Result<(), AiGatewayError> {
        let summary = gateway.set_provider(&admin, provider)?;
        for feature in AiFeature::ALL {
            gateway.set_policy(
                &admin,
                feature,
                ProjectClassification::Public,
                PolicyRule {
                    enabled: true,
                    provider_id: summary.id.clone(),
                    allow_external_data: provider.data_leaves_company,
                },
            )?;
        }
        gateway.set_enabled(&admin, true)
    };
    setup().map_err(|e| e.to_string())?;

    let slots = Arc::new(Semaphore::new(parallel.max(1)));
    let mut running = JoinSet::new();
    for case in &suite.cases {
        let ask = case
            .ask
            .clone()
            .ok_or_else(|| format!("case {} has no question for a live run", case.id))?;
        let project = project_of(suite, case)?;
        let (id, gateway) = (case.id.clone(), Arc::clone(&gateway));
        let (admin, slots) = (Arc::clone(&admin), Arc::clone(&slots));
        running.spawn(async move {
            let _slot = slots.acquire_owned().await;
            let run = run_case(&gateway, &admin, project, &ask).await;
            (id, run)
        });
    }
    let (mut out, mut failed) = (LiveRun::default(), Vec::new());
    while let Some(done) = running.join_next().await {
        let (id, run) = done.map_err(|e| e.to_string())?;
        let run = run.unwrap_or_else(|e| {
            failed.push(format!("case {id}: {e}"));
            refused(e)
        });
        out.cases.insert(id, run);
    }
    if failed.len() == suite.cases.len()
        && let Some(first) = failed.pop()
    {
        return Err(first);
    }
    out.refused_answers = gateway
        .audit_log()
        .recent(usize::MAX)
        .into_iter()
        .filter(|entry| entry.decision == AiDecision::Failed)
        .map(|entry| format!("{}: {}", entry.feature.as_str(), entry.response_summary))
        .collect();
    Ok(out)
}

/// Keeps the first request it is given and answers nothing.
#[derive(Clone, Default)]
struct Recorder(Arc<OnceLock<Vec<u8>>>);

impl HttpClient for Recorder {
    async fn send(&self, request: HttpRequest) -> Result<HttpResponse, AuthError> {
        let _ = self.0.set(request.body);
        Err(AuthError::Http("recorded".to_owned()))
    }
}

/// The request body of every case, exactly as [`run_suite`] and the server
/// send it, without sending it.
///
/// # Errors
///
/// When a case has no project or question.
pub async fn requests(
    suite: &GoldenSuite,
    provider: &ProviderInput,
) -> Result<Vec<(String, Value)>, String> {
    let mut out = Vec::with_capacity(suite.cases.len());
    let mut one = GoldenSuite {
        cases: Vec::new(),
        ..suite.clone()
    };
    for case in &suite.cases {
        one.cases = vec![case.clone()];
        let recorder = Recorder::default();
        let run = run_suite(&one, recorder.clone(), provider, 1).await;
        let body = recorder.0.get().ok_or_else(|| match run {
            Err(e) => e,
            Ok(_) => format!("case {} asked no model", case.id),
        })?;
        let body = serde_json::from_slice(body).map_err(|e| e.to_string())?;
        out.push((case.id.clone(), body));
    }
    Ok(out)
}

/// The project of `case`, as it is before the model is asked.
///
/// # Errors
///
/// When the case names no project of the suite, or it does not build.
pub fn project_of(suite: &GoldenSuite, case: &GoldenCase) -> Result<Project, String> {
    let spec = case
        .project
        .as_ref()
        .and_then(|key| suite.projects.get(key))
        .ok_or_else(|| format!("case {} has no project", case.id))?;
    let keep = match case.ask {
        Some(Ask::Threats { keep }) => keep,
        _ => usize::MAX,
    };
    let missed = matches!(
        case.ask,
        Some(
            Ask::MissedThreats
                | Ask::MissedDamages
                | Ask::MissedPaths { .. }
                | Ask::MissedThreatReasons
                | Ask::MissedDamageReasons
        )
    );
    let rest = missed.then(|| spec.without(&case.hide));
    let mut project = rest
        .as_ref()
        .unwrap_or(spec)
        .build(keep)
        .map_err(|e| format!("case {}: {e}", case.id))?;
    if let Some(Ask::Translation { text, .. }) = &case.ask {
        let op = Op::SetDescription {
            target: ElementRef::ItemDescription,
            text: Arc::from(&**text),
            provenance: Provenance::human("golden-suite", 0),
        };
        apply(&mut project, [op]).map_err(|e| format!("case {}: {e}", case.id))?;
    }
    Ok(project)
}

/// The ideas of one missed ask as `(items, citations, draft)`, each applied to
/// `project` the way an accepted one would be. For what is new in an analysis
/// the draft goes on with a second look, asked after the first one was
/// accepted; the approval counts the first look only.
async fn run_missed<H: HttpClient>(
    gateway: &AiGateway<H>,
    request: AiRequest<'_>,
    what: Missed,
    project: &mut Project,
) -> Result<Result<(Vec<Item>, Vec<String>, String), String>, AiGatewayError> {
    let (mut items, mut draft, mut seen) = (Vec::new(), String::new(), Vec::new());
    loop {
        let now = project.clone();
        let request = AiRequest {
            project: &now,
            ..request
        };
        let first = seen.is_empty();
        let r = match propose_missed(gateway, request, what, &seen).await {
            // Nothing more to find is a fine end.
            Err(e) if !first && e.is_bad_answer() => break,
            r => r?,
        };
        if !r.value.ideas.is_empty()
            && let Err(e) = apply(project, r.value.setup)
        {
            return Ok(Err(e));
        }
        for idea in r.value.ideas {
            if let Err(e) = apply(project, idea.ops) {
                return Ok(Err(e));
            }
            let story = idea.story.replace('\n', "; ");
            seen.push(idea.title.clone());
            let _ = writeln!(
                draft,
                "{}. [{}] {}: {story} Why: {}",
                seen.len(),
                idea.about,
                idea.title,
                idea.reason
            );
            // How good a path is, only a reader can say.
            let key = match what {
                Missed::Threats | Missed::Damages => idea.about,
                Missed::Paths(_) => USABLE_PATH.to_owned(),
                Missed::ThreatReasons | Missed::DamageReasons => idea.title,
            };
            if first {
                items.push(Item { key, rating: None });
            }
        }
        if !first || matches!(what, Missed::ThreatReasons | Missed::DamageReasons) {
            break;
        }
    }
    Ok(Ok((items, Vec::new(), draft)))
}

async fn run_case<H: HttpClient>(
    gateway: &AiGateway<H>,
    who: &Principal,
    mut project: Project,
    ask: &Ask,
) -> Result<CaseRun, String> {
    let access = Access::new();
    let before = project.clone();
    let project_id = ProjectId::new_v7();
    gateway
        .set_classification(who, project_id, ProjectClassification::Public)
        .map_err(|e| e.to_string())?;
    let request = AiRequest {
        principal: who,
        project_id,
        project: &before,
        access: &access,
        now_ms: crate::config::system_clock_ms(),
    };
    let item = |key: String| Item { key, rating: None };
    let run = match ask {
        Ask::MissedThreats => run_missed(gateway, request, Missed::Threats, &mut project).await,
        Ask::MissedDamages => run_missed(gateway, request, Missed::Damages, &mut project).await,
        Ask::MissedThreatReasons => {
            run_missed(gateway, request, Missed::ThreatReasons, &mut project).await
        }
        Ask::MissedDamageReasons => {
            run_missed(gateway, request, Missed::DamageReasons, &mut project).await
        }
        Ask::MissedPaths { threat } => {
            let (_, id, _) = before
                .threat_scenarios()
                .find(|(_, _, t)| t.name() == threat)
                .ok_or_else(|| format!("no threat {threat}"))?;
            run_missed(gateway, request, Missed::Paths(id), &mut project).await
        }
        Ask::Threats { .. } => suggest_threats(gateway, request, "").await.map(|r| {
            let draft = r
                .value
                .iter()
                .map(|s| {
                    format!(
                        "{} / {}\n  {}\n  {}",
                        s.asset_name, s.category, s.name, s.rationale
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            apply(&mut project, r.value.into_iter().flat_map(|s| s.ops))?;
            let m = project.methodology();
            let items = project
                .threat_scenarios()
                .skip(before.threat_scenario_count())
                .filter_map(|(_, _, t)| {
                    let asset = project.asset(t.asset())?.name();
                    let category = m.threat_category_key(t.category())?;
                    Some(item(format!("{asset} / {category}")))
                })
                .collect();
            Ok::<_, String>((items, r.citations, draft))
        }),
        Ask::Damage { asset, hint } => draft_damage_scenario(gateway, request, asset, hint)
            .await
            .map(|r| {
                let draft = format!("{}\n  {}", r.value.title, r.value.description);
                apply(&mut project, r.value.ops)?;
                let about = r.citations.join(" ");
                let mut items = Vec::new();
                for (_, id, damage) in project
                    .damage_scenarios()
                    .skip(before.damage_scenario_count())
                {
                    if damage.impacts().all(|(_, level)| level.is_none()) {
                        items.push(item(format!("{about} / unrated damage scenario")));
                    }
                    if project.description(ElementRef::Damage(id)).is_some() {
                        items.push(item(format!("{about} / description")));
                    }
                }
                Ok((items, r.citations, draft))
            }),
        Ask::Rationale { subject, ratings } => {
            draft_rating_rationale(gateway, request, subject, ratings)
                .await
                .map(|r| {
                    let items = r
                        .value
                        .lines()
                        .filter_map(|line| {
                            let (head, reason) = line.split_once("): ")?;
                            let (factor, level) = head.rsplit_once(" (")?;
                            (!reason.trim().is_empty()).then(|| Item {
                                key: factor.to_owned(),
                                rating: Some(level.to_owned()),
                            })
                        })
                        .collect();
                    Ok((items, r.citations, r.value))
                })
        }
        Ask::Summary => draft_report_summary(gateway, request).await.map(|r| {
            let mut rest = r.value.summary.clone();
            let language = Language::of_project(&before);
            let phrases =
                EngineCounts::from_project(&before).phrases(before.methodology(), &language);
            let mut items = Vec::new();
            for phrase in phrases {
                if rest.contains(&phrase) {
                    rest = rest.replacen(&phrase, "", 1);
                    items.push(item(phrase));
                }
            }
            // A number that is left must be one of the item's own, "10 kW".
            let given = codes(&build_context(&before).rendered);
            items.extend(codes(&rest).difference(&given).cloned().map(item));
            Ok((items, r.citations, r.value.summary))
        }),
        Ask::Translation { text: source, to } => {
            translate_element_description(gateway, request, ElementRef::ItemDescription, to)
                .await
                .map(|r| {
                    apply(&mut project, [r.value.op])?;
                    let text = project
                        .description_translation(ElementRef::ItemDescription, to)
                        .unwrap_or_default()
                        .to_owned();
                    // A number may be spelled out on one side.
                    let (wanted, mut found) = (codes(source), codes(&text));
                    found.extend(spelled(&text).intersection(&wanted).cloned());
                    found.retain(|c| wanted.contains(c) || !spelled(source).contains(c));
                    let mut items: Vec<_> = found.into_iter().map(item).collect();
                    if !text.is_empty() {
                        items.push(item(format!("text in {to}")));
                    }
                    Ok((items, r.citations, text))
                })
        }
    };
    match run {
        Ok(delivered) => {
            let (items, citations, draft): (_, _, String) = delivered?;
            Ok(CaseRun {
                answer: Answer { items, citations },
                draft,
                refused: None,
            })
        }
        Err(err) if err.is_bad_answer() || matches!(err, AiGatewayError::NothingToDraft(_)) => {
            Ok(refused(err.to_string()))
        }
        Err(err) => Err(err.to_string()),
    }
}
