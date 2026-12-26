//! Golden runs from the command line (AI-06): what decides whether an AI
//! feature may run.
//!
//! ```text
//! aegis-golden --mode live --provider-id local --url http://127.0.0.1:8080 \
//!     --model qwen3-4b --gate-file <AEGIS_STATE_DIR>/ai_golden_gate.json
//! ```
//!
//! - `live` asks a model every case through the server's own gateway. With
//!   `--gate-file` it approves what passed and withdraws what failed; the
//!   server reads the file when it starts. `--provider-id` and `--model` must
//!   be those of the provider in the server's settings. The API key comes
//!   from `AEGIS_AI_API_KEY`.
//! - `prompts` prints the request of every case, one JSON object per line.
//! - `answers-file` scores answers that were made elsewhere (a JSON object of
//!   case ID to answer). It approves nothing.
//! - `self-check` scores the expected answers themselves. It approves nothing.
//!
//! The report goes to standard output as JSON, the figures to standard error.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use aegis_auth::http::HyperClient;
use aegis_server::ai_gateway::{ANSWER_TIMEOUT, AiFeature, ProviderAdapter, ProviderInput, prompt};
use aegis_server::golden::{Answer, Gate, Version};
use aegis_server::golden_harness::{
    GoldenReport, GoldenSuite, baseline_reference_answer, builtin_suite, evaluate_suite,
    first_suite, load_suite,
};
use aegis_server::golden_live::{LiveRun, requests, run_suite};

const USAGE: &str = "\
Usage: aegis-golden [--suite builtin|1.0.0|<path>] [--mode self-check|answers-file|live|prompts]
  self-check, answers-file: [--prompt <version>] [--model <name>] [--answers <path>]
  live, prompts: --url <base URL> --model <name> [--provider-id <id>]
                 [--adapter openai|anthropic] [--external] [--parallel <n>]
                 [--answers-out <path>] [--drafts <path>] [--gate-file <path>]";

#[derive(Default)]
struct Args {
    values: BTreeMap<String, String>,
    external: bool,
}

impl Args {
    fn parse(mut args: impl Iterator<Item = String>) -> Result<Self, String> {
        const KNOWN: [&str; 12] = [
            "--suite",
            "--mode",
            "--prompt",
            "--model",
            "--answers",
            "--url",
            "--provider-id",
            "--adapter",
            "--parallel",
            "--answers-out",
            "--drafts",
            "--gate-file",
        ];
        let mut out = Self::default();
        while let Some(flag) = args.next() {
            if flag == "--external" {
                out.external = true;
            } else if KNOWN.contains(&&*flag) {
                let value = args
                    .next()
                    .ok_or_else(|| format!("missing value for {flag}"))?;
                out.values.insert(flag, value);
            } else {
                return Err(format!("unknown argument: {flag}"));
            }
        }
        Ok(out)
    }

    fn get(&self, flag: &str) -> Option<&str> {
        self.values.get(flag).map(String::as_str)
    }

    fn need(&self, flag: &str) -> Result<&str, String> {
        self.get(flag).ok_or_else(|| format!("{flag} is required"))
    }

    fn provider(&self) -> Result<ProviderInput, String> {
        Ok(ProviderInput {
            id: self.get("--provider-id").unwrap_or("local").to_owned(),
            adapter: match self.get("--adapter").unwrap_or("openai") {
                "openai" => ProviderAdapter::OpenAiCompatible,
                "anthropic" => ProviderAdapter::AnthropicMessages,
                other => return Err(format!("unknown --adapter: {other}")),
            },
            base_url: self.need("--url")?.to_owned(),
            model: self.need("--model")?.to_owned(),
            data_leaves_company: self.external,
            model_license: "measured only".to_owned(),
            // A local server takes any key.
            api_key: std::env::var("AEGIS_AI_API_KEY").unwrap_or_else(|_| "local".to_owned()),
        })
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    match run(args).await {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("{e}\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

/// `Ok(false)` when the run was made and did not pass.
async fn run(args: Vec<String>) -> Result<bool, String> {
    let args = Args::parse(args.into_iter())?;
    let suite_name = args.get("--suite").unwrap_or("builtin");
    let suite = match suite_name {
        "builtin" => builtin_suite(),
        "1.0.0" => first_suite(),
        path => load_suite(Path::new(path)),
    }?;
    let mode = args.get("--mode").unwrap_or("self-check");
    if args.get("--gate-file").is_some() && (mode != "live" || suite_name != "builtin") {
        return Err("only a live run of the built-in suite can approve a feature".to_owned());
    }
    // Answers from elsewhere are scored under the name the caller gives them.
    let named = |feature: &str| Version {
        feature: feature.to_owned(),
        prompt: args.get("--prompt").unwrap_or("v1").to_owned(),
        model: args.get("--model").unwrap_or("reference").to_owned(),
    };
    let mut gate = Gate::default();
    let report = match mode {
        "self-check" => evaluate_suite(&suite, named, &mut gate, |case| {
            Ok(baseline_reference_answer(case))
        })?,
        "answers-file" => {
            let path = args.need("--answers")?;
            let raw = std::fs::read_to_string(path).map_err(|e| format!("read {path}: {e}"))?;
            let answers: BTreeMap<String, Answer> =
                serde_json::from_str(&raw).map_err(|e| format!("read {path}: {e}"))?;
            evaluate_suite(&suite, named, &mut gate, |case| {
                Ok(answers.get(&case.id).cloned().unwrap_or_default())
            })?
        }
        "prompts" => {
            for (id, request) in requests(&suite, &args.provider()?).await? {
                println!("{}", serde_json::json!({ "case": id, "request": request }));
            }
            return Ok(true);
        }
        "live" => live(&args, &suite, &mut gate).await?,
        other => return Err(format!("unknown --mode: {other}")),
    };
    let json = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
    println!("{json}");
    for f in &report.features {
        let s = f.score;
        eprintln!(
            "{:<20} {:>3} cases: {} of {} expected facts delivered, {} of {} delivered facts right{}: {}",
            f.feature,
            f.cases,
            s.matched,
            s.expected,
            s.matched,
            s.produced,
            if s.rated > 0 {
                format!(", {} of {} ratings kept", s.agreed, s.rated)
            } else {
                String::new()
            },
            if f.gate_allowed {
                "passed"
            } else {
                "NOT passed"
            },
        );
    }
    Ok(report.passed)
}

async fn live(args: &Args, suite: &GoldenSuite, gate: &mut Gate) -> Result<GoldenReport, String> {
    let provider = args.provider()?;
    let parallel = args
        .get("--parallel")
        .map_or(Ok(4), str::parse)
        .map_err(|e| format!("--parallel: {e}"))?;
    let gate_file = args.get("--gate-file").map(PathBuf::from);
    if let Some(path) = &gate_file {
        // Approvals of other providers stay.
        *gate = Gate::load(path, &suite.suite_version)?;
    }
    let started = Instant::now();
    let http = HyperClient::new().with_timeout(ANSWER_TIMEOUT);
    let run = run_suite(suite, http, &provider, parallel).await?;
    print_run(suite, &run, started.elapsed());

    let answers: BTreeMap<&String, &Answer> =
        run.cases.iter().map(|(id, c)| (id, &c.answer)).collect();
    for (flag, json) in [
        ("--answers-out", serde_json::to_vec_pretty(&answers)),
        ("--drafts", serde_json::to_vec_pretty(&run.cases)),
    ] {
        if let Some(path) = args.get(flag) {
            let json = json.map_err(|e| e.to_string())?;
            std::fs::write(path, json).map_err(|e| format!("write {path}: {e}"))?;
        }
    }

    let model = format!("{}/{}", provider.id, provider.model);
    let version = |feature: &str| Version {
        feature: feature.to_owned(),
        prompt: AiFeature::ALL
            .into_iter()
            .find(|f| f.as_str() == feature)
            .map(prompt::version)
            .unwrap_or_default(),
        model: model.clone(),
    };
    let report = evaluate_suite(suite, version, gate, |case| {
        Ok(run
            .cases
            .get(&case.id)
            .map(|c| c.answer.clone())
            .unwrap_or_default())
    })?;
    if let Some(path) = &gate_file {
        gate.save(path, &suite.suite_version)?;
        eprintln!("approvals written to {}", path.display());
    }
    Ok(report)
}

fn print_run(suite: &GoldenSuite, run: &LiveRun, took: Duration) {
    let undelivered = run.cases.values().filter(|c| c.refused.is_some()).count();
    eprintln!(
        "suite {}: {} cases in {:.0} s; {} answers refused, {} of them for good",
        suite.suite_version,
        suite.cases.len(),
        took.as_secs_f64(),
        run.refused_answers.len(),
        undelivered,
    );
    for why in &run.refused_answers {
        eprintln!("  refused: {why}");
    }
    for (id, case) in &run.cases {
        if let Some(why) = &case.refused {
            eprintln!("  not delivered: {id}: {why}");
        }
    }
}
