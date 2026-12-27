//! Live golden runs measure what the server serves (AI-06): the same gateway,
//! the same prompts, the same checks.

use std::collections::BTreeMap;

use aegis_auth::AuthError;
use aegis_auth::http::{HttpClient, HttpRequest, HttpResponse};
use aegis_server::ai_gateway::prompt::codes;
use aegis_server::ai_gateway::{AiFeature, ProviderAdapter, ProviderInput, golden_version};
use aegis_server::golden::{Answer, Gate, Version};
use aegis_server::golden_harness::{GoldenSuite, builtin_suite, evaluate_suite};
use aegis_server::golden_live::{LiveRun, requests, run_suite};
use ring::digest::{SHA256, digest};
use serde_json::{Map, Value, json};

/// A model that writes something acceptable for every field it is asked for,
/// except that it never answers about an element in `silent_on`.
#[derive(Clone, Copy)]
struct Writer {
    silent_on: &'static str,
}

impl HttpClient for Writer {
    async fn send(&self, request: HttpRequest) -> Result<HttpResponse, AuthError> {
        let body: Value = serde_json::from_slice(&request.body).expect("json");
        let user = body["messages"][1]["content"].as_str().expect("user");
        let fields = body["response_format"]["json_schema"]["schema"]["properties"]
            .as_object()
            .expect("fields");
        let japanese = user.contains("Write in Japanese.");
        // A second look has to bring something else, in every area it asks for.
        let again = user.contains("Already proposed");
        let mut answer = Map::new();
        for (place, (name, shape)) in fields.iter().enumerate() {
            if shape["type"] == "array" {
                let from = if again { 3 + place } else { 0 };
                answer.insert(name.clone(), ideas(shape, japanese, from));
                continue;
            }
            // `T1: "Unlock command" of ...`, or the text to translate.
            let given = user
                .lines()
                .find_map(|l| l.strip_prefix(&format!("{name}: \"")))
                .and_then(|l| l.split('"').next())
                .map(str::to_owned)
                .or_else(|| {
                    let text = user.split_once("\nText:\n")?.1;
                    let codes = codes(text).into_iter().collect::<Vec<_>>().join(" ");
                    // Every number, and a line for every paragraph.
                    Some(codes + &"\nx".repeat(text.matches("\n\n").count()))
                })
                .unwrap_or_default();
            let text = if !self.silent_on.is_empty() && given == self.silent_on {
                String::new()
            } else if japanese {
                format!("これは {given} です")
            } else if user.contains("Write in English.") {
                format!("This is {given} here")
            } else {
                format!("Es ist {given} da")
            };
            answer.insert(name.clone(), json!(text));
        }
        let content = Value::Object(answer).to_string();
        Ok(HttpResponse {
            status: 200,
            headers: Vec::new(),
            body: json!({ "choices": [{ "message": { "content": content } }] })
                .to_string()
                .into_bytes(),
        })
    }
}

/// Three different ideas in the shape of `list`, about whatever it offers
/// first, or as many as it must or may have. `from` is the first one's word.
fn ideas(list: &Value, japanese: bool, from: usize) -> Value {
    const WORDS: [(&str, &str); 9] = [
        ("red", "赤"),
        ("green", "緑"),
        ("blue", "青"),
        ("black", "黒"),
        ("white", "白"),
        ("yellow", "黄"),
        ("brown", "茶"),
        ("purple", "紫"),
        ("grey", "灰"),
    ];
    fn fill(shape: &Value, n: usize, japanese: bool) -> Value {
        if let Some(choices) = shape["enum"].as_array() {
            return choices[n % choices.len()].clone();
        }
        if let Some(fields) = shape["properties"].as_object() {
            let fill = |(name, shape): (&String, _)| (name.clone(), fill(shape, n, japanese));
            return fields.iter().map(fill).collect();
        }
        if shape["type"] == "array" {
            return json!([fill(&shape["items"], n, japanese)]);
        }
        json!(if japanese {
            format!("これは{}です", WORDS[n % 9].1)
        } else {
            format!("This is {} here", WORDS[n % 9].0)
        })
    }
    let limit = |name: &str| list[name].as_u64().map(|n| n as usize);
    let count = limit("minItems").unwrap_or(0).max(3);
    (from..from + count.min(limit("maxItems").expect("maxItems")))
        .map(|n| fill(&list["items"], n, japanese))
        .collect()
}

fn provider() -> ProviderInput {
    ProviderInput {
        id: "local".into(),
        adapter: ProviderAdapter::OpenAiCompatible,
        base_url: "http://127.0.0.1:1".into(),
        model: "m1".into(),
        data_leaves_company: false,
        model_license: "Apache-2.0".into(),
        api_key: "k".into(),
    }
}

fn version(feature: &str) -> Version {
    let feature = AiFeature::ALL
        .into_iter()
        .find(|f| f.as_str() == feature)
        .expect("feature");
    golden_version(feature, &provider().summary())
}

/// The features a run approves, without the two whose hidden parts only a
/// real model finds.
fn score(suite: &GoldenSuite, answers: &BTreeMap<String, Answer>, gate: &mut Gate) -> Vec<bool> {
    let report = evaluate_suite(suite, version, gate, |case| {
        Ok(answers.get(&case.id).cloned().unwrap_or_default())
    })
    .expect("scores");
    report
        .features
        .iter()
        .filter(|f| !matches!(&*f.feature, "missed_threats" | "missed_damages"))
        .map(|f| f.gate_allowed)
        .collect()
}

fn answers(run: &LiveRun) -> BTreeMap<String, Answer> {
    run.cases
        .iter()
        .map(|(id, case)| (id.clone(), case.answer.clone()))
        .collect()
}

#[tokio::test]
async fn a_live_run_scores_what_an_answers_file_with_the_same_answers_scores() {
    let suite = builtin_suite().expect("suite");
    let good = run_suite(&suite, Writer { silent_on: "" }, &provider(), 8)
        .await
        .expect("run");
    assert_eq!(good.refused_answers, Vec::<String>::new());
    let mut gate = Gate::default();
    assert_eq!(score(&suite, &answers(&good), &mut gate), [true; 7]);

    // The same answers after a trip through the file `answers-file` reads.
    let file = serde_json::to_string(&answers(&good)).expect("write");
    let read: BTreeMap<String, Answer> = serde_json::from_str(&file).expect("read");
    let mut again = Gate::default();
    assert_eq!(score(&suite, &read, &mut again), [true; 7]);

    // One threat in two hundred facts missing is a failure and withdraws
    // the approval of this feature only.
    let silent = Writer {
        silent_on: "Alarm signal",
    };
    let worse = run_suite(&suite, silent, &provider(), 8)
        .await
        .expect("run");
    assert!(!worse.refused_answers.is_empty());
    score(&suite, &answers(&worse), &mut gate);
    for feature in AiFeature::ALL {
        let ideas = matches!(feature, AiFeature::MissedThreats | AiFeature::MissedDamages);
        assert_eq!(
            gate.allows(&version(feature.as_str())),
            feature != AiFeature::ThreatSuggestions && !ideas
        );
    }
}

/// A model that gives the recorded answer with the list it is asked for, and
/// has nothing to add at a second look.
#[derive(Clone)]
struct Recorded(BTreeMap<String, Value>);

impl HttpClient for Recorded {
    async fn send(&self, request: HttpRequest) -> Result<HttpResponse, AuthError> {
        let body: Value = serde_json::from_slice(&request.body).expect("json");
        let list = &body["response_format"]["json_schema"]["schema"]["required"][0];
        let content = if body.to_string().contains("Already proposed") {
            "{}".to_owned()
        } else {
            let list = list.as_str().expect("list");
            let answer = self.0.values().find(|a| a.get(list).is_some());
            answer.expect("recorded").to_string()
        };
        Ok(HttpResponse {
            status: 200,
            headers: Vec::new(),
            body: json!({ "choices": [{ "message": { "content": content } }] })
                .to_string()
                .into_bytes(),
        })
    }
}

/// What Qwen3-8B, tuned on the rows of `tools/assist-model/missed`, answered
/// to these questions: training and serving agree on the shape.
#[tokio::test]
async fn a_recorded_answer_of_a_tuned_model_passes_every_check() {
    let recorded: BTreeMap<String, Value> =
        serde_json::from_str(include_str!("recorded_tuned_answers.json")).expect("recorded");
    let mut suite = builtin_suite().expect("suite").clone();
    suite.cases.retain(|c| recorded.contains_key(&c.id));
    assert_eq!(suite.cases.len(), 3);
    let mut run = run_suite(&suite, Recorded(recorded.clone()), &provider(), 1)
        .await
        .expect("run");
    // The end of a second look. An empty first one fails the count below.
    run.refused_answers
        .retain(|r| !r.ends_with("no idea in the answer"));
    assert_eq!(run.refused_answers, Vec::<String>::new());
    for (id, case) in &run.cases {
        let list = recorded[id].as_object().and_then(|o| o.values().next());
        let sent = list.and_then(Value::as_array).expect("list").len();
        assert_eq!(case.answer.items.len(), sent, "{id}");
    }
}

#[tokio::test]
async fn an_unreachable_model_ends_the_run_without_a_verdict() {
    struct Down;
    impl HttpClient for Down {
        async fn send(&self, _: HttpRequest) -> Result<HttpResponse, AuthError> {
            Err(AuthError::Http("connection refused".into()))
        }
    }
    let suite = builtin_suite().expect("suite");
    assert!(run_suite(&suite, Down, &provider(), 4).await.is_err());
}

#[tokio::test]
async fn a_case_the_provider_fails_on_is_a_missed_case() {
    struct Flaky(Writer);
    impl HttpClient for Flaky {
        async fn send(&self, request: HttpRequest) -> Result<HttpResponse, AuthError> {
            if String::from_utf8_lossy(&request.body).contains("Alarm signal") {
                return Err(AuthError::Http("request timed out".into()));
            }
            self.0.send(request).await
        }
    }
    let suite = builtin_suite().expect("suite");
    let run = run_suite(&suite, Flaky(Writer { silent_on: "" }), &provider(), 8)
        .await
        .expect("run");
    assert_eq!(run.cases.len(), suite.cases.len());
    let missed = run.cases.values().filter(|c| c.refused.is_some()).count();
    assert!(missed > 0 && missed < suite.cases.len());
}

#[tokio::test]
async fn what_the_model_reads_changes_only_with_its_version() {
    let suite = builtin_suite().expect("suite");
    let sent = requests(&suite, &provider()).await.expect("requests");
    assert_eq!(sent.len(), suite.cases.len());
    let mut all = suite.suite_version.clone();
    for feature in AiFeature::ALL {
        all.push_str(&version(feature.as_str()).prompt);
    }
    let versions = hex(all.as_bytes());
    let text: String = sent.iter().map(|(_, body)| body.to_string()).collect();
    assert_eq!(
        (&*versions, &*hex(text.as_bytes())),
        (VERSIONS, REQUESTS),
        "The model reads something else now. If the first value did not change, raise LAYOUT in \
         ai_gateway/prompt.rs (or the suite's version). Then put both new values here and \
         measure again: approvals of the old version no longer count."
    );
}

const VERSIONS: &str = "68aa44a56e01d35f";
const REQUESTS: &str = "d119dc121c6a343e";

fn hex(bytes: &[u8]) -> String {
    digest(&SHA256, bytes).as_ref()[..8]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
