//! CLI golden-set evaluation runner (`aegis-golden`) for AI prompt/model gating (AI-06).
//!
//! Usage:
//! - Self-check built-in suite:
//!   `aegis-golden --suite builtin --prompt v1 --model reference --mode self-check`
//! - Score answers produced by a real model run (JSON map `case_id -> Answer`):
//!   `aegis-golden --suite builtin --prompt v2 --model gpt-5 --mode answers-file --answers out.json`

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::ExitCode;

use aegis_server::golden::{Answer, Gate};
use aegis_server::golden_harness::{
    baseline_reference_answer, builtin_suite, evaluate_suite, load_suite,
};

fn usage() -> &'static str {
    "Usage: aegis-golden [--suite builtin|<path>] [--prompt <ver>] [--model <name>] [--mode self-check|answers-file] [--answers <path>]"
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let mut suite_arg = "builtin".to_owned();
    let mut prompt_ver = "v1".to_owned();
    let mut model = "reference".to_owned();
    let mut mode = "self-check".to_owned();
    let mut answers_path: Option<PathBuf> = None;

    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--help" | "-h" => {
                println!("{}", usage());
                return ExitCode::SUCCESS;
            }
            "--suite" => match args.next() {
                Some(v) => suite_arg = v,
                None => {
                    eprintln!("missing value for --suite\n{}", usage());
                    return ExitCode::from(2);
                }
            },
            "--prompt" => match args.next() {
                Some(v) => prompt_ver = v,
                None => {
                    eprintln!("missing value for --prompt\n{}", usage());
                    return ExitCode::from(2);
                }
            },
            "--model" => match args.next() {
                Some(v) => model = v,
                None => {
                    eprintln!("missing value for --model\n{}", usage());
                    return ExitCode::from(2);
                }
            },
            "--mode" => match args.next() {
                Some(v) => mode = v,
                None => {
                    eprintln!("missing value for --mode\n{}", usage());
                    return ExitCode::from(2);
                }
            },
            "--answers" => match args.next() {
                Some(v) => answers_path = Some(PathBuf::from(v)),
                None => {
                    eprintln!("missing value for --answers\n{}", usage());
                    return ExitCode::from(2);
                }
            },
            other => {
                eprintln!("unknown argument: {other}\n{}", usage());
                return ExitCode::from(2);
            }
        }
    }

    let suite = if suite_arg == "builtin" {
        builtin_suite()
    } else {
        load_suite(&PathBuf::from(&suite_arg))
    };
    let suite = match suite {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error loading golden suite: {e}");
            return ExitCode::from(2);
        }
    };

    let mut gate = Gate::default();
    let report = match mode.as_str() {
        "self-check" => evaluate_suite(&suite, &prompt_ver, &model, &mut gate, |gc| {
            Ok(baseline_reference_answer(gc))
        }),
        "answers-file" => {
            let Some(path) = answers_path else {
                eprintln!("--answers <path> is required for --mode answers-file");
                return ExitCode::from(2);
            };
            let raw = match std::fs::read_to_string(&path) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("error reading answers file {}: {e}", path.display());
                    return ExitCode::from(2);
                }
            };
            let map: BTreeMap<String, Answer> = match serde_json::from_str(&raw) {
                Ok(m) => m,
                Err(e) => {
                    eprintln!("invalid answers JSON: {e}");
                    return ExitCode::from(2);
                }
            };
            evaluate_suite(&suite, &prompt_ver, &model, &mut gate, |gc| {
                Ok(map.get(&gc.id).cloned().unwrap_or_default())
            })
        }
        other => {
            eprintln!("unknown --mode: {other}\n{}", usage());
            return ExitCode::from(2);
        }
    };

    match report {
        Ok(rep) => {
            match serde_json::to_string_pretty(&rep) {
                Ok(json) => println!("{json}"),
                Err(e) => {
                    eprintln!("failed to serialize report: {e}");
                    return ExitCode::from(2);
                }
            }
            if rep.passed {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Err(e) => {
            eprintln!("evaluation failed: {e}");
            ExitCode::from(2)
        }
    }
}
