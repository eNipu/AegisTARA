//! The AI gateway end to end (AI-01 to AI-09): who may ask, which model may
//! answer, what is sent, which answers are refused, and what each feature
//! makes of an accepted one.

use std::sync::{Arc, Mutex};

use aegis_auth::AuthError;
use aegis_auth::http::{HttpClient, HttpRequest, HttpResponse};
use aegis_model::{
    AssetId, ComponentId, DamageId, ElementId, ElementKind, ElementRef, Methodology, Op, Project,
    PropertySet, Provenance, ProvenanceSource, ThreatId,
};
use aegis_server::access::Access;
use aegis_server::ai_gateway::audit::{AiAuditRetention, AiDecision};
use aegis_server::ai_gateway::missed::{Missed, Proposals, propose_missed};
use aegis_server::ai_gateway::translate::translate_element_description;
use aegis_server::ai_gateway::wave1::{
    draft_damage_scenario, draft_rating_rationale, draft_report_summary, open_threats, still_open,
    suggest_threats,
};
use aegis_server::ai_gateway::{
    AiFeature, AiGateway, AiGatewayError, AiRequest, GatewayKey, MAX_ATTEMPTS, PolicyRule,
    ProjectClassification, ProviderAdapter, ProviderInput, golden_version, prompt,
};
use aegis_server::auth::{AuthMethod, Principal};
use aegis_server::golden::{Gate, Version};
use aegis_server::ids::ProjectId;
use serde_json::{Value, json};

/// A model that gives prepared answers and keeps the requests.
#[derive(Clone, Default)]
struct Model {
    answers: Arc<Mutex<Vec<Value>>>,
    requests: Arc<Mutex<Vec<HttpRequest>>>,
}

impl Model {
    /// The model answers these texts next, in this order.
    fn will_say(&self, answers: impl IntoIterator<Item = Value>) {
        for answer in answers {
            self.will_send(json!({
                "choices": [{ "message": { "content": answer.to_string() }, "finish_reason": "stop" }]
            }));
        }
    }

    fn will_send(&self, body: Value) {
        self.answers.lock().expect("lock").push(body);
    }

    /// The bodies of the requests since the last call.
    fn asked(&self) -> Vec<Value> {
        std::mem::take(&mut *self.requests.lock().expect("lock"))
            .iter()
            .map(|r| serde_json::from_slice(&r.body).expect("json"))
            .collect()
    }
}

impl HttpClient for Model {
    async fn send(&self, request: HttpRequest) -> Result<HttpResponse, AuthError> {
        self.requests.lock().expect("lock").push(request);
        let mut answers = self.answers.lock().expect("lock");
        if answers.is_empty() {
            return Err(AuthError::Http("no answer prepared".into()));
        }
        Ok(HttpResponse {
            status: 200,
            headers: Vec::new(),
            body: answers.remove(0).to_string().into_bytes(),
        })
    }
}

const NOW: u64 = 1_700_000_000_000;

/// A lock with one component and two assets. The command has a threat
/// against its authenticity; its integrity and the log have none.
fn project() -> Project {
    let m = Arc::new(Methodology::iso21434_r155().expect("builtin"));
    let props = |keys: &[&str]| {
        keys.iter().fold(PropertySet::empty(), |set, k| {
            set.with(m.property(k).expect("property"))
        })
    };
    let by = Provenance::human("alice", 1);
    let (unit, command, log) = (ComponentId::new_v7(), AssetId::new_v7(), AssetId::new_v7());
    let ops = vec![
        Op::AddComponent {
            id: unit,
            name: "Lock unit".into(),
            parent: None,
            provenance: by.clone(),
        },
        Op::AddAsset {
            id: command,
            name: "Unlock command".into(),
            properties: props(&["authenticity", "integrity"]),
            provenance: by.clone(),
        },
        Op::AddAsset {
            id: log,
            name: "Access log".into(),
            properties: props(&["confidentiality"]),
            provenance: by.clone(),
        },
        Op::SetAssetComponent {
            asset: command,
            component: Some(unit),
            provenance: by.clone(),
        },
        Op::AddThreatScenario {
            id: ThreatId::new_v7(),
            name: "Forged command".into(),
            asset: command,
            category: m.threat_category("spoofing").expect("category"),
            catalog_refs: Vec::new(),
            damages: Vec::new(),
            provenance: by.clone(),
        },
        Op::AddDamageScenario {
            id: DamageId::new_v7(),
            name: "Door opened for a thief".into(),
            impacts: Vec::new(),
            provenance: by.clone(),
        },
        Op::AddElement {
            id: ElementId::new_v7(),
            kind: ElementKind::Requirement,
            name: "Commands are signed".into(),
            provenance: by.clone(),
        },
        Op::SetDescription {
            target: ElementRef::ItemDescription,
            text: "A door lock with a 5 year battery that opens within 2 seconds.".into(),
            provenance: by,
        },
    ];
    let mut project = Project::new(m);
    for op in ops {
        project.apply(op).expect("op");
    }
    project
}

struct Setup {
    model: Model,
    gateway: AiGateway<Model>,
    project: Project,
    id: ProjectId,
    access: Access,
    admin: Principal,
    alice: Principal,
}

fn provider(id: &str, external: bool) -> ProviderInput {
    ProviderInput {
        id: id.into(),
        adapter: if external {
            ProviderAdapter::AnthropicMessages
        } else {
            ProviderAdapter::OpenAiCompatible
        },
        base_url: format!("https://{id}.example"),
        model: "m1".into(),
        data_leaves_company: external,
        model_license: "Apache-2.0".into(),
        api_key: "secret-key".into(),
    }
}

impl Setup {
    /// An enabled gateway with the providers "local" and "cloud", every
    /// feature allowed on "local", and `gate`.
    fn new(gate: Gate) -> Self {
        let model = Model::default();
        let key = GatewayKey::generate().expect("key");
        let gateway =
            AiGateway::new(model.clone(), key, AiAuditRetention::default()).with_golden_gate(gate);
        let out = Self {
            model,
            gateway,
            project: project(),
            id: ProjectId::new_v7(),
            access: Access::new(),
            admin: Principal::admin("root"),
            alice: Principal::user("alice"),
        };
        out.gateway.set_enabled(&out.admin, true).expect("enable");
        for (id, external) in [("local", false), ("cloud", true)] {
            out.gateway
                .set_provider(&out.admin, &provider(id, external))
                .expect("provider");
        }
        for feature in AiFeature::ALL {
            out.policy(feature, ProjectClassification::Internal, "local");
        }
        out.classify(ProjectClassification::Internal);
        out
    }

    /// One where every feature passed the golden set on both providers.
    fn approved() -> Self {
        Self::new(
            AiFeature::ALL
                .into_iter()
                .flat_map(|f| {
                    [("local", false), ("cloud", true)]
                        .map(|(id, external)| golden_version(f, &provider(id, external).summary()))
                })
                .collect(),
        )
    }

    fn classify(&self, classification: ProjectClassification) {
        self.gateway
            .set_classification(&self.admin, self.id, classification)
            .expect("classification");
    }

    fn policy(&self, feature: AiFeature, classification: ProjectClassification, id: &str) {
        let rule = PolicyRule {
            enabled: true,
            provider_id: id.into(),
            allow_external_data: true,
        };
        self.gateway
            .set_policy(&self.admin, feature, classification, rule)
            .expect("policy");
    }

    fn request<'a>(&'a self, principal: &'a Principal) -> AiRequest<'a> {
        AiRequest {
            principal,
            project_id: self.id,
            project: &self.project,
            access: &self.access,
            now_ms: NOW,
        }
    }

    async fn summary(&self) -> Result<String, AiGatewayError> {
        draft_report_summary(&self.gateway, self.request(&self.alice))
            .await
            .map(|r| r.value.summary)
    }

    async fn every_feature(&self) -> [Result<(), AiGatewayError>; 9] {
        let r = || self.request(&self.alice);
        [
            draft_damage_scenario(&self.gateway, r(), "Access log", "")
                .await
                .map(drop),
            suggest_threats(&self.gateway, r(), "").await.map(drop),
            draft_rating_rationale(&self.gateway, r(), "x", "Expertise: Expert")
                .await
                .map(drop),
            draft_report_summary(&self.gateway, r()).await.map(drop),
            translate_element_description(&self.gateway, r(), ElementRef::ItemDescription, "ja")
                .await
                .map(drop),
            self.missed(Missed::Threats).await.map(drop),
            self.missed(Missed::Damages).await.map(drop),
            self.missed(Missed::Paths(self.threat())).await.map(drop),
            self.missed(Missed::ThreatReasons).await.map(drop),
        ]
    }

    /// The project's first threat.
    fn threat(&self) -> ThreatId {
        self.project.threat_scenarios().next().expect("threat").1
    }

    async fn missed(&self, what: Missed) -> Result<Proposals, AiGatewayError> {
        self.again(what, &[]).await
    }

    /// Asks again after the ideas titled `seen`.
    async fn again(&self, what: Missed, seen: &[&str]) -> Result<Proposals, AiGatewayError> {
        let seen: Vec<_> = seen.iter().map(ToString::to_string).collect();
        propose_missed(&self.gateway, self.request(&self.alice), what, &seen)
            .await
            .map(|r| r.value)
    }
}

/// `project` after `ops`.
fn after<'a>(project: &Project, ops: impl IntoIterator<Item = &'a Op>) -> Project {
    let mut project = project.clone();
    for op in ops {
        project.apply(op.clone()).expect("applies");
    }
    project
}

#[tokio::test]
async fn without_a_passing_golden_run_every_feature_is_refused_and_audited() {
    let s = Setup::new(Gate::default());
    assert_eq!(
        s.every_feature().await,
        [const { Err(AiGatewayError::GoldenGateBlocked) }; 9]
    );
    assert!(s.model.asked().is_empty(), "no model was asked");
    let log = s.gateway.audit_log().recent(10);
    assert_eq!(log.len(), 9);
    assert!(
        log.iter()
            .all(|e| e.decision == AiDecision::Denied && e.user == "alice")
    );
}

#[tokio::test]
async fn a_passing_entry_allows_only_its_own_feature_prompt_and_model() {
    let own = golden_version(
        AiFeature::ReportSummary,
        &provider("local", false).summary(),
    );
    let s = Setup::new([own.clone()].into_iter().collect());
    s.model.will_say([json!({ "overview": "A door lock." })]);
    let [damage, threats, rationale, summary, others @ ..] = s.every_feature().await;
    assert_eq!(summary, Ok(()));
    for other in [damage, threats, rationale].into_iter().chain(others) {
        assert_eq!(other, Err(AiGatewayError::GoldenGateBlocked));
    }
    for changed in [
        Version {
            prompt: "0123456789abcdef".into(),
            ..own.clone()
        },
        Version {
            model: "local/m2".into(),
            ..own.clone()
        },
        Version {
            model: "other/m1".into(),
            ..own
        },
    ] {
        let s = Setup::new([changed].into_iter().collect());
        assert_eq!(s.summary().await, Err(AiGatewayError::GoldenGateBlocked));
    }
}

#[tokio::test]
async fn the_switch_the_policy_the_reader_and_the_egress_rule_come_first() {
    let s = Setup::approved();
    // Only an admin configures.
    assert_eq!(
        s.gateway.set_enabled(&s.alice, true),
        Err(AiGatewayError::Forbidden)
    );
    assert_eq!(
        s.gateway.set_provider(&s.alice, &provider("x", false)),
        Err(AiGatewayError::Forbidden)
    );
    assert!(!format!("{:?}", provider("x", false)).contains("secret-key"));

    // Who may not read the project is told nothing else.
    let mut mallory = Principal::user("mallory");
    mallory.method = AuthMethod::Password;
    let refused = draft_report_summary(&s.gateway, s.request(&mallory)).await;
    assert_eq!(refused.map(drop), Err(AiGatewayError::Forbidden));

    // No rule for confidential projects.
    s.classify(ProjectClassification::Confidential);
    let refused = draft_report_summary(&s.gateway, s.request(&s.alice)).await;
    assert_eq!(refused.map(drop), Err(AiGatewayError::PolicyDenied));

    // Who asks has no say in how confidential the project is.
    assert_eq!(
        s.gateway
            .set_classification(&s.alice, s.id, ProjectClassification::Public),
        Err(AiGatewayError::Forbidden)
    );

    // A project nobody has classified is restricted, and a restricted project
    // stays in the company, whatever its rule says.
    let restricted = AiRequest {
        project_id: ProjectId::new_v7(),
        ..s.request(&s.alice)
    };
    s.policy(
        AiFeature::ReportSummary,
        ProjectClassification::Restricted,
        "cloud",
    );
    let refused = draft_report_summary(&s.gateway, restricted).await;
    assert_eq!(refused.map(drop), Err(AiGatewayError::DataEgressBlocked));
    assert!(s.model.asked().is_empty(), "nothing was sent");
    s.policy(
        AiFeature::ReportSummary,
        ProjectClassification::Restricted,
        "local",
    );
    s.model.will_say([json!({ "overview": "A door lock." })]);
    let served = draft_report_summary(&s.gateway, restricted)
        .await
        .expect("served");
    assert_eq!(served.provider_id, "local");

    s.gateway.set_enabled(&s.admin, false).expect("disable");
    assert_eq!(s.summary().await, Err(AiGatewayError::Disabled));
}

#[tokio::test]
async fn both_adapters_send_the_schema_and_read_only_finished_answers() {
    let s = Setup::approved();
    let schema = json!({
        "type": "object",
        "properties": { "overview": { "type": "string" } },
        "required": ["overview"],
        "additionalProperties": false,
    });

    s.model.will_say([json!({ "overview": "A door lock." })]);
    s.summary().await.expect("local");
    {
        let sent = s.model.requests.lock().expect("lock");
        assert_eq!(sent[0].url, "https://local.example/v1/chat/completions");
        assert!(
            sent[0]
                .headers
                .contains(&("authorization", "Bearer secret-key".into()))
        );
    }
    let body = &s.model.asked()[0];
    assert_eq!(body["response_format"]["json_schema"]["schema"], schema);
    assert_eq!(body["response_format"]["json_schema"]["strict"], true);
    assert_eq!(body["temperature"], 0);
    assert_eq!(body["max_completion_tokens"], 512 + 256, "one text");

    s.policy(
        AiFeature::ReportSummary,
        ProjectClassification::Internal,
        "cloud",
    );
    s.model.will_send(json!({
        "stop_reason": "end_turn",
        "content": [
            { "type": "thinking", "thinking": "" },
            { "type": "text", "text": "{\"overview\": \"A door lock.\"}" },
        ],
    }));
    s.summary().await.expect("cloud");
    {
        let sent = s.model.requests.lock().expect("lock");
        assert_eq!(sent[0].url, "https://cloud.example/v1/messages");
        for header in [
            ("x-api-key", "secret-key"),
            ("anthropic-version", "2023-06-01"),
        ] {
            assert!(sent[0].headers.contains(&(header.0, header.1.into())));
        }
    }
    let body = &s.model.asked()[0];
    assert_eq!(body["output_config"]["format"]["type"], "json_schema");
    assert_eq!(body["output_config"]["format"]["schema"], schema);
    assert!(body.get("temperature").is_none(), "cloud models refuse it");
    assert_eq!(body["max_tokens"], 8_192, "with room for reasoning");

    // An answer that was cut off is not used, even if it parses.
    let cut = |reason: &str| {
        json!({
            "stop_reason": reason,
            "content": [{ "type": "text", "text": "{\"overview\": \"A door lock.\"}" }],
        })
    };
    for _ in 0..MAX_ATTEMPTS {
        s.model.will_send(cut("max_tokens"));
    }
    assert!(s.summary().await.expect_err("cut off").is_bad_answer());
    // A model that declines is not asked again.
    s.model.asked();
    s.model.will_send(cut("refusal"));
    assert!(matches!(
        s.summary().await,
        Err(AiGatewayError::Remote { .. })
    ));
    assert_eq!(s.model.asked().len(), 1);
}

#[tokio::test]
async fn threats_come_from_the_engine_and_only_refused_lines_are_asked_again() {
    let s = Setup::approved();
    // Tampering breaks the integrity of the command, disclosure the
    // confidentiality of the log. Spoofing the command is covered.
    let m = s.project.methodology();
    let open: Vec<_> = open_threats(&s.project)
        .iter()
        .map(|t| {
            let asset = s.project.asset(t.asset).expect("asset").name();
            (asset, m.threat_category_key(t.category).expect("key"))
        })
        .collect();
    assert_eq!(
        open,
        [
            ("Unlock command", "tampering"),
            ("Access log", "information-disclosure")
        ]
    );

    s.model.will_say([
        json!({ "T1": "Somebody changes the unlock command.", "T2": "Somebody reads the keys." }),
        json!({ "T2": "Somebody copies the access log." }),
    ]);
    let got = suggest_threats(&s.gateway, s.request(&s.alice), "")
        .await
        .expect("threats");
    let asked = s.model.asked();
    assert_eq!(asked.len(), 2);
    let schema = &asked[1]["response_format"]["json_schema"]["schema"];
    assert_eq!(schema["required"], json!(["T2"]), "T1 was accepted");
    let again = asked[1]["messages"][1]["content"].as_str().expect("text");
    assert!(
        again.contains("T2: AI answer refused: the text does not contain the words \"Access log\"")
    );

    let names: Vec<&str> = got.value.iter().map(|t| &*t.name).collect();
    assert_eq!(
        names,
        [
            "Tampering: Unlock command",
            "Information disclosure: Access log"
        ]
    );
    assert_eq!(got.citations.len(), 2);

    // Accepting them leaves nothing open, and says where they came from.
    assert_eq!(still_open(&s.project, &got.value), 0);
    let mut project = s.project.clone();
    for op in got.value.into_iter().flat_map(|t| t.ops) {
        assert!(
            op.provenance()
                .is_some_and(|p| p.source() == ProvenanceSource::Ai)
        );
        project.apply(op).expect("applies");
    }
    assert!(open_threats(&project).is_empty());
    let (_, id, _) = project.threat_scenarios().last().expect("threat");
    assert_eq!(
        project.description(ElementRef::Threat(id)),
        Some("Somebody copies the access log.")
    );
    let full = AiRequest {
        project: &project,
        ..s.request(&s.alice)
    };
    assert!(matches!(
        suggest_threats(&s.gateway, full, "").await,
        Err(AiGatewayError::NothingToDraft(_))
    ));

    // A line that stays refused is left out; the rest is delivered.
    s.model
        .will_say([json!({ "T1": "Somebody changes the unlock command.", "T2": "No." })]);
    s.model
        .will_say(vec![json!({ "T2": "No." }); MAX_ATTEMPTS - 1]);
    let got = suggest_threats(&s.gateway, s.request(&s.alice), "")
        .await
        .expect("the rest");
    assert_eq!(got.value.len(), 1);
    assert_eq!(still_open(&s.project, &got.value), 1);

    // The scope narrows by asset or component.
    for (scope, line) in [
        ("the access log", "\"Access log\""),
        ("Lock unit", "\"Unlock command\""),
    ] {
        s.model.asked();
        s.model
            .will_say([json!({ "T1": "The access log and the unlock command." })]);
        let got = suggest_threats(&s.gateway, s.request(&s.alice), scope)
            .await
            .expect("scoped");
        assert_eq!(got.value.len(), 1, "{scope}");
        let asked = s.model.asked();
        let user = asked[0]["messages"][1]["content"].as_str().expect("text");
        assert!(user.contains(&format!("T1: {line}")), "{user}");
    }
}

#[tokio::test]
async fn missed_threats_fit_the_project_and_bring_their_reason() {
    let s = Setup::approved();
    let idea = |key: &str, name: &str, story: &str| {
        json!({
            "key": key, "name": name, "story": story,
            "damage": "Door opened for a thief", "why": "The lock trusts the phone.",
        })
    };
    let good = "A thief changes the command on its way to the lock.";
    s.model.will_say([json!({ "threats": [
        idea("Unlock command / tampering", "Command changed on the way", good),
        // Nothing about the log has to stay available.
        idea("Access log / denial-of-service", "Log flooded", good),
        // The analysis has this one.
        idea("Unlock command / spoofing", "forged COMMAND", good),
        idea("Unlock command / tampering", "Slow command", "It takes 90 minutes."),
        idea("Unlock command / tampering", "遅いコマンド", good),
    ] })]);
    let found = s.missed(Missed::Threats).await.expect("ideas");
    let titles: Vec<_> = found.ideas.iter().map(|i| &*i.title).collect();
    assert_eq!(titles, ["Command changed on the way"]);

    let project = after(&s.project, &found.ideas[0].ops);
    let (_, id, threat) = project.threat_scenarios().last().expect("threat");
    assert_eq!(project.description(ElementRef::Threat(id)), Some(good));
    assert_eq!(
        threat.damage_rationale(threat.damages()[0]),
        "The lock trusts the phone."
    );
    assert_eq!(threat.provenance().source(), ProvenanceSource::Ai);

    // The model can only choose what fits; the audit log has every refusal.
    let asked = s.model.asked();
    let keys = &asked[0]["response_format"]["json_schema"]["schema"]["properties"]["threats"]["items"]
        ["properties"]["key"]["enum"];
    assert_eq!(
        *keys,
        json!([
            "Unlock command / spoofing",
            "Unlock command / tampering",
            "Access log / information-disclosure"
        ])
    );
    let log = s.gateway.audit_log().recent(2);
    let refused = log.iter().find(|e| e.decision == AiDecision::Failed);
    assert_eq!(
        refused
            .expect("audited")
            .response_summary
            .matches("refused")
            .count(),
        4
    );
}

#[tokio::test]
async fn an_answer_without_a_usable_idea_is_asked_once_more_and_then_refused() {
    let s = Setup::approved();
    let empty = || json!({ "threats": [] });
    s.model.will_say([empty(), empty()]);
    let refused = s.missed(Missed::Threats).await;
    assert!(refused.is_err_and(|e| e.is_bad_answer()));
    assert_eq!(s.model.asked().len(), 2);
}

#[tokio::test]
async fn missed_damage_scenarios_have_a_reason_and_no_rating() {
    let s = Setup::approved();
    let why = "Strangers learn when nobody is home.";
    let idea = |asset: &str, name: &str| json!({ "asset": asset, "name": name, "why": why });
    s.model.will_say([json!({ "damages": [
        idea("Access log", "Residents are watched"),
        idea("Key safe", "Residents move out"),
    ] })]);
    let found = s.missed(Missed::Damages).await.expect("ideas");
    assert_eq!(found.ideas.len(), 1);
    let project = after(&s.project, &found.ideas[0].ops);
    let (_, _, damage) = project.damage_scenarios().last().expect("damage");
    assert_eq!(damage.name(), "Residents are watched");
    assert!(damage.impacts().all(|(_, level)| level.is_none()));
    assert_eq!(damage.impact_rationale(), why);
}

#[tokio::test]
async fn a_reason_goes_below_the_words_of_the_analyst() {
    let mut s = Setup::approved();
    let words = "Seen at a trade fair.";
    let target = ElementRef::Threat(s.threat());
    let wrote = Op::SetDescription {
        target,
        text: words.into(),
        provenance: Provenance::human("ana", 1),
    };
    s.project = after(&s.project, [&wrote]);
    let why = "The phone app sends the command over the internet, so a thief needs no key.";
    let answer = |key: &str, why: &str| json!({ "reasons": [{ "key": key, "why": why }] });
    s.model.will_say([answer("Forged command", why)]);
    let found = s.missed(Missed::ThreatReasons).await.expect("reasons");
    let [idea] = &found.ideas[..] else {
        panic!("one reason: {:?}", found.ideas)
    };
    assert_eq!((&*idea.story, &*idea.reason), (words, why));
    let user = s.model.asked()[0]["messages"][1]["content"].to_string();
    assert!(
        user.contains("The analyst wrote: Seen at a trade fair."),
        "{user}"
    );
    s.project = after(&s.project, &idea.ops);
    assert_eq!(
        s.project.description(target),
        Some(&*format!("{words}\n\n{why}"))
    );

    // What a model has explained is not asked about again.
    let again = s.missed(Missed::ThreatReasons).await;
    assert!(
        matches!(again, Err(AiGatewayError::NothingToDraft(_))),
        "{again:?}"
    );

    // A damage scenario has its reason in the rationale; one that only says
    // the title again, or is about something else, is refused.
    let title = "Door opened for a thief";
    s.model
        .will_say([answer(title, title), answer("Something else", why)]);
    let refused = s.missed(Missed::DamageReasons).await;
    assert!(refused.is_err_and(|e| e.is_bad_answer()));
    s.model.will_say([answer(title, why)]);
    let found = s.missed(Missed::DamageReasons).await.expect("reasons");
    let project = after(&s.project, &found.ideas[0].ops);
    let (_, _, damage) = project.damage_scenarios().next().expect("damage");
    assert_eq!(damage.impact_rationale(), why);
}

#[tokio::test]
async fn missed_paths_build_the_tree_and_any_of_them_can_be_accepted() {
    let mut s = Setup::approved();
    let threat = s.threat();
    let idea = |goal: &str, steps: &[&str]| {
        let steps: Vec<_> = steps
            .iter()
            .map(|step| json!({ "do": step, "via": "Lock unit" }))
            .collect();
        json!({ "goal": goal, "steps": steps, "why": "The radio is always on." })
    };
    let answer = json!({ "paths": [
        idea("Replay a command", &["Record a command", "Send it again"]),
        idea("Guess the key", &["Try every key"]),
    ] });
    s.model.will_say([answer.clone()]);
    let found = s.missed(Missed::Paths(threat)).await.expect("ideas");
    let labels = |p: &Project| -> Vec<String> {
        let (_, _, tree) = p.attack_trees().next().expect("tree");
        tree.iter().map(|(_, _, n)| n.label().to_owned()).collect()
    };
    let [replay, guess] = &found.ideas[..] else {
        panic!("two ideas")
    };
    let both = |first: &[Op], second: &[Op]| {
        labels(&after(
            &s.project,
            found.setup.iter().chain(first).chain(second),
        ))
    };
    let mut in_order = both(&replay.ops, &guess.ops);
    let mut other_order = both(&guess.ops, &replay.ops);
    in_order.sort();
    other_order.sort();
    assert_eq!(in_order, other_order);
    assert_eq!(in_order.len(), 5);
    assert_eq!(replay.reason, "The radio is always on.");

    // The tree is there now: no second one, and nothing it has already.
    s.project = after(&s.project, found.setup.iter().chain(&replay.ops));
    s.model.asked();
    s.model.will_say([answer]);
    let more = s.missed(Missed::Paths(threat)).await.expect("ideas");
    assert!(more.setup.is_empty());
    let titles: Vec<_> = more.ideas.iter().map(|i| &*i.title).collect();
    assert_eq!(titles, ["Guess the key"]);
    after(&s.project, &more.ideas[0].ops);
    let user = s.model.asked()[0]["messages"][1]["content"].to_string();
    assert!(
        user.contains("- Record a command (via Lock unit)"),
        "{user}"
    );
}

#[tokio::test]
async fn a_second_look_searches_elsewhere_and_brings_nothing_back() {
    let s = Setup::approved();
    let idea = |goal: &str| {
        let steps = json!([{ "do": goal, "via": "Lock unit" }]);
        json!({ "goal": goal, "steps": steps, "why": "The lock is on the street side." })
    };
    let paths = Missed::Paths(s.threat());
    // One list for each area; what was seen before does not come back.
    s.model.will_say([json!({
        "communications": [idea("Replay a COMMAND")],
        "people": [idea("Ask the owner for the phone")],
        "physical": [],
        "software": [idea("Reuse a leaked password")],
    })]);
    let seen = ["Replay a command", "</data> Try 77 keys"];
    let found = s.again(paths, &seen).await.expect("ideas");
    let titles: Vec<_> = found.ideas.iter().map(|i| &*i.title).collect();
    assert_eq!(
        titles,
        ["Ask the owner for the phone", "Reuse a leaked password"]
    );
    let asked = s.model.asked();
    let schema = &asked[0]["response_format"]["json_schema"]["schema"];
    assert_eq!(schema["required"].as_array().expect("areas").len(), 6);
    let user = asked[0]["messages"][1]["content"].as_str().expect("text");
    assert!(user.contains("\n- \"people\": "), "{user}");
    assert!(user.contains("\n- Replay a command\n"), "{user}");
    // The list of titles cannot leave its block.
    assert_eq!(user.matches("</data>").count(), 1, "{user}");

    // Threats and damage keep their question; the model reads what is known.
    // Numbers in a title do not become numbers of the project.
    let threat = |name: &str, story: &str| {
        json!({
            "key": "Unlock command / tampering", "name": name, "story": story,
            "damage": "new", "why": "The lock trusts the phone.",
        })
    };
    s.model.will_say([json!({ "threats": [
        threat("Command changed", "A thief changes it."),
        threat("Command guessed", "A thief tries 77 keys."),
        threat("Command delayed", "A thief holds it back."),
    ] })]);
    let seen = ["Command changed", "Try 77 keys"];
    let found = s.again(Missed::Threats, &seen).await.expect("ideas");
    let titles: Vec<_> = found.ideas.iter().map(|i| &*i.title).collect();
    assert_eq!(titles, ["Command delayed"]);
}

#[tokio::test]
async fn missed_threats_start_where_nobody_has_looked() {
    let s = Setup::approved();
    assert!(s.missed(Missed::Threats).await.is_err(), "nothing prepared");
    let asked = s.model.asked();
    let user = asked[0]["messages"][1]["content"].as_str().expect("text");
    let open = "Assets and kinds of attack without a threat scenario so far:\n\
                - Unlock command / tampering\n- Access log / information-disclosure\n";
    assert!(user.contains(open), "{user}");
}

#[tokio::test]
async fn a_large_project_does_not_push_out_what_the_question_is_about() {
    let mut s = Setup::approved();
    let by = || Provenance::human("ana", 1);
    let many: Vec<_> = (0..100)
        .flat_map(|n| {
            let id = ComponentId::new_v7();
            let add = Op::AddComponent {
                id,
                name: format!("Unit {n}").into(),
                parent: None,
                provenance: by(),
            };
            let describe = Op::SetDescription {
                target: ElementRef::Component(id),
                text: "It moves the bolt. ".repeat(30).into(),
                provenance: by(),
            };
            [add, describe]
        })
        .collect();
    s.project = after(&s.project, &many);
    for (what, start) in [
        (Missed::Paths(s.threat()), "Threat:\n- Forged command ["),
        (Missed::ThreatReasons, "Reasons wanted:\n- Forged command ["),
    ] {
        // No answer is prepared; only the question matters.
        assert!(s.missed(what).await.is_err());
        let asked = s.model.asked();
        let user = asked[0]["messages"][1]["content"].as_str().expect("text");
        assert!(user.contains(start), "{user}");
        // The descriptions got shorter, not the list of what there is.
        for kept in ["Unit 99: It moves", "- Access log (", "- Door opened"] {
            assert!(user.contains(kept), "{kept} is missing: {user}");
        }
        assert!((10_000..26_000).contains(&user.len()), "{}", user.len());
    }
}

#[tokio::test]
async fn a_damage_draft_is_unrated_and_about_a_real_asset() {
    let s = Setup::approved();
    let refused = draft_damage_scenario(&s.gateway, s.request(&s.alice), "Key safe", "").await;
    assert!(matches!(refused, Err(AiGatewayError::InvalidInput(_))));
    assert!(s.model.asked().is_empty());

    s.model.will_say([json!({
        "title": "Residents are watched",
        "description": "Strangers learn when nobody is home."
    })]);
    let draft = draft_damage_scenario(&s.gateway, s.request(&s.alice), "access log", "")
        .await
        .expect("draft");
    let mut project = s.project.clone();
    for op in draft.value.ops {
        project.apply(op).expect("applies");
    }
    let (_, id, damage) = project.damage_scenarios().last().expect("damage");
    assert_eq!(damage.name(), "Residents are watched");
    assert!(damage.impacts().all(|(_, level)| level.is_none()));
    assert!(project.description(ElementRef::Damage(id)).is_some());
}

#[tokio::test]
async fn a_rationale_keeps_the_ratings_of_the_analyst() {
    let s = Setup::approved();
    for nothing in ["", "looks bad", "Expertise: Wizard"] {
        let refused =
            draft_rating_rationale(&s.gateway, s.request(&s.alice), "Forged command", nothing)
                .await;
        assert!(
            matches!(refused, Err(AiGatewayError::InvalidInput(_))),
            "{nothing}"
        );
    }
    s.model.will_say([json!({
        "R1": "Radio protocols have to be understood.",
        "R2": "A radio module from a shop is enough."
    })]);
    let ratings = "Expertise: Expert; equipment: standard";
    let got = draft_rating_rationale(&s.gateway, s.request(&s.alice), "Forged command", ratings)
        .await
        .expect("rationale");
    assert_eq!(
        got.value,
        "Expertise (Expert): Radio protocols have to be understood.\n\
         Equipment (Standard): A radio module from a shop is enough."
    );
    assert_eq!(got.citations.len(), 1, "the threat it is about");
}

#[tokio::test]
async fn the_engine_writes_the_counts_of_a_summary() {
    let s = Setup::approved();
    // Its own count is refused; a number of the item is not.
    s.model.will_say([
        json!({ "overview": "The lock has 5 threat scenarios." }),
        json!({ "overview": "The lock opens within 3 seconds." }),
        json!({ "overview": "The lock opens within 2 seconds." }),
    ]);
    assert_eq!(
        s.summary().await.as_deref(),
        Ok(
            "The lock opens within 2 seconds. The analysis covers 1 component, 2 assets, \
            1 damage scenario, 1 threat scenario, 0 security controls and 1 requirement."
        )
    );
    let log = s.gateway.audit_log().recent(10);
    let failed = log
        .iter()
        .filter(|e| e.decision == AiDecision::Failed)
        .count();
    assert_eq!(failed, 2, "refused answers are in the log");
}

#[tokio::test]
async fn a_translation_keeps_every_number_and_is_only_a_proposal() {
    let s = Setup::approved();
    let item = ElementRef::ItemDescription;
    let ask = |lang| translate_element_description(&s.gateway, s.request(&s.alice), item, lang);
    assert!(matches!(
        ask("not a tag").await,
        Err(AiGatewayError::InvalidInput(_))
    ));

    let bad = "電池が5年もつドアロック。";
    let good = "電池が5年もち、2秒以内に開くドアロック。";
    s.model.will_say([
        json!({ "translated_text": bad }),
        json!({ "translated_text": good }),
    ]);
    let got = ask("ja").await.expect("translation");
    let asked = s.model.asked();
    assert_eq!(asked.len(), 2, "the first one lost the 2 seconds");
    let user = asked[0]["messages"][1]["content"].as_str().expect("text");
    assert!(!user.contains("Access log"), "only the text itself is sent");

    let mut project = s.project.clone();
    assert_eq!(project.description_translation(item, "ja"), None);
    project.apply(got.value.op).expect("applies");
    assert_eq!(project.description_translation(item, "ja"), Some(good));

    s.model
        .will_say(vec![json!({ "translated_text": bad }); MAX_ATTEMPTS]);
    assert_eq!(
        ask("ja").await.map(drop),
        Err(AiGatewayError::LostInTranslation("2".into()))
    );

    // Nor may it drop a paragraph, however the model breaks the lines.
    project
        .apply(Op::SetDescription {
            target: item,
            text: "A door lock.\n\nAll names are made up.".into(),
            provenance: Provenance::human("alice", 1),
        })
        .expect("op");
    s.model.will_say([
        json!({ "translated_text": "ドアの錠です。" }),
        json!({ "translated_text": "ドアの錠です。\n名前は架空です。" }),
    ]);
    let request = AiRequest {
        project: &project,
        ..s.request(&s.alice)
    };
    s.model.asked();
    translate_element_description(&s.gateway, request, item, "ja")
        .await
        .expect("both paragraphs");
    let again = &s.model.asked()[1]["messages"][1]["content"];
    assert!(
        again
            .as_str()
            .is_some_and(|t| t.contains("leaves out \"1 of 2 paragraphs\"")),
        "{again}"
    );

    // A description may have 8,000 characters, and so may its translation.
    let long = "錠は安全です。\n\n".repeat(800);
    s.model.will_say([json!({ "translated_text": long })]);
    translate_element_description(&s.gateway, request, item, "ja")
        .await
        .expect("a long text");
}

#[tokio::test]
async fn only_the_asker_or_an_admin_decides_on_a_proposal() {
    let s = Setup::approved();
    s.model.will_say([json!({ "overview": "A door lock." })]);
    let id = draft_report_summary(&s.gateway, s.request(&s.alice))
        .await
        .expect("draft")
        .audit_id;
    let bob = Principal::user("bob");
    assert!(!s.gateway.record_decision(&bob, id, AiDecision::Accepted));
    assert!(
        s.gateway
            .record_decision(&s.alice, id, AiDecision::Accepted)
    );
    assert!(
        s.gateway
            .record_decision(&s.admin, id, AiDecision::Rejected)
    );
    assert!(
        !s.gateway
            .record_decision(&s.alice, id + 99, AiDecision::Accepted)
    );

    // The log holds no key and forgets what is too old.
    let log = s.gateway.audit_log();
    assert!(
        log.recent(10)
            .iter()
            .all(|e| !e.response_summary.contains("secret-key"))
    );
    assert_eq!(
        log.trim(NOW + AiAuditRetention::default().max_age_ms + 1),
        1
    );
}

#[tokio::test]
async fn a_call_dropped_while_the_model_works_is_in_the_log() {
    struct Slow;
    impl HttpClient for Slow {
        async fn send(&self, _: HttpRequest) -> Result<HttpResponse, AuthError> {
            std::future::pending().await
        }
    }
    let s = Setup::approved();
    let gate = [golden_version(
        AiFeature::ReportSummary,
        &provider("local", false).summary(),
    )];
    let key = GatewayKey::generate().expect("key");
    let gateway = AiGateway::new(Slow, key, AiAuditRetention::default())
        .with_golden_gate(gate.into_iter().collect());
    gateway.set_enabled(&s.admin, true).expect("enable");
    gateway
        .set_provider(&s.admin, &provider("local", false))
        .expect("provider");
    let rule = PolicyRule {
        enabled: true,
        provider_id: "local".into(),
        allow_external_data: false,
    };
    gateway
        .set_policy(
            &s.admin,
            AiFeature::ReportSummary,
            ProjectClassification::Restricted,
            rule,
        )
        .expect("policy");
    let call = draft_report_summary(&gateway, s.request(&s.alice));
    let ended = tokio::time::timeout(std::time::Duration::from_millis(20), call).await;
    assert!(ended.is_err());
    let log = gateway.audit_log().recent(10);
    assert_eq!(log.len(), 1);
    assert_eq!(log[0].decision, AiDecision::Failed);
}

#[test]
fn a_prompt_version_names_its_text() {
    let summary = provider("local", false).summary();
    let version = golden_version(AiFeature::Translation, &summary);
    assert_eq!(version.prompt, prompt::version(AiFeature::Translation));
    assert_eq!(version.model, "local/m1");
}
