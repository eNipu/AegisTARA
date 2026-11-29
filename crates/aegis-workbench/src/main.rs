//! The `aegis-workbench` binary: opens the workbench window.

#![forbid(unsafe_code)]

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn main() {
    // Warnings and errors go to standard error; `RUST_LOG` sets the level.
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();
    aegis_workbench::app::run(std::env::args_os().nth(1).map(std::path::PathBuf::from));
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn main() {
    eprintln!("aegis-workbench runs on macOS and Windows");
    std::process::exit(1);
}
