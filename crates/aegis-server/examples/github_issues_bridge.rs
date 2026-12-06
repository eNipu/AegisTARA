//! Example external bridge mirroring AegisTARA requirements into GitHub Issues
//! (INT-07, D20).
//!
//! Reads a local `aegis-project v1` snapshot file (e.g. saved from `OpenProject`)
//! and mirrors unlinked requirements to a GitHub repository.

use std::fs::File;
use std::sync::Arc;

use aegis_auth::http::HyperClient;
use aegis_model::{Methodology, Project};
use aegis_server::config::system_clock_ms;
use aegis_server::github_bridge::{GitHubBridgeConfig, mirror_requirements_to_github};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let snapshot_path = std::env::var("AEGIS_PROJECT_SNAPSHOT")
        .map_err(|_| "set AEGIS_PROJECT_SNAPSHOT to a project snapshot path")?;
    let owner = std::env::var("GITHUB_OWNER").map_err(|_| "set GITHUB_OWNER")?;
    let repo = std::env::var("GITHUB_REPO").map_err(|_| "set GITHUB_REPO")?;
    let github_token = std::env::var("GITHUB_TOKEN").map_err(|_| "set GITHUB_TOKEN")?;
    let api_base_url =
        std::env::var("GITHUB_API_URL").unwrap_or_else(|_| "https://api.github.com".to_owned());

    let meth = Arc::new(Methodology::iso21434_r155()?);
    let project = Project::load(File::open(&snapshot_path)?, meth)?;
    let cfg = GitHubBridgeConfig {
        api_base_url,
        owner,
        repo,
        github_token,
    };
    let report = mirror_requirements_to_github(
        &HyperClient::new(),
        &cfg,
        &project,
        "sa:github-bridge",
        system_clock_ms(),
    )
    .await?;
    println!(
        "Mirrored {} requirement(s), skipped {} already linked.",
        report.created.len(),
        report.skipped
    );
    for item in &report.created {
        println!(
            "  {} -> #{} ({})",
            item.requirement_id, item.number, item.html_url
        );
    }
    Ok(())
}
