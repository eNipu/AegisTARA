//! The `aegis` command line tool. Its one command is `report` (RPT-07);
//! see [`aegis_client::report::headless`].

#![forbid(unsafe_code)]

use std::process::ExitCode;

use aegis_client::report::headless::{self, Request, USAGE};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.split_first() {
        Some((command, rest)) if command == "report" => report(rest),
        _ => Err(USAGE.to_owned()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("aegis: {message}");
            ExitCode::FAILURE
        }
    }
}

fn report(args: &[String]) -> Result<(), String> {
    let request = Request::parse(args).map_err(|e| format!("{e}\n{USAGE}"))?;
    // Never an argument: other users of the machine can read those.
    let var = |name: &str| std::env::var(name).map_err(|_| format!("{name} is required"));
    let (username, password) = (var("AEGIS_USERNAME")?, var("AEGIS_PASSWORD")?);
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?
        .block_on(headless::run(request, &username, &password))
}
