//! Example external-plugin bridge mirroring AegisTARA cybersecurity requirements
//! into GitHub Issues via the public API (INT-07, D20).

use std::sync::Arc;

use aegis_auth::http::{HttpClient, HttpRequest, is_loopback_url};
use aegis_model::{
    ElementId, ElementKind, ElementRef, ExternalRef, ExternalSystem, Op, Project, Provenance,
};
use serde::Deserialize;
use serde_json::json;
use thiserror::Error;

/// Configuration for mirroring requirements into a GitHub repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitHubBridgeConfig {
    /// GitHub API base URL (e.g. `https://api.github.com`, or loopback `http://` in tests).
    pub api_base_url: String,
    /// Repository owner.
    pub owner: String,
    /// Repository name.
    pub repo: String,
    /// GitHub personal access token or fine-grained token (`issues: write`).
    pub github_token: String,
}

/// Errors returned by the GitHub Issues bridge.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum BridgeError {
    /// Invalid repository or API base URL.
    #[error("invalid bridge configuration: {0}")]
    InvalidConfig(&'static str),
    /// Transport error talking to GitHub.
    #[error("GitHub transport error: {0}")]
    Transport(String),
    /// Unexpected HTTP status or payload from GitHub.
    #[error("GitHub returned HTTP {status}")]
    Remote {
        /// HTTP status code.
        status: u16,
    },
}

/// One requirement mirrored to GitHub Issues.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MirroredIssue {
    /// Source requirement ID.
    pub requirement_id: ElementId,
    /// GitHub issue number.
    pub number: u64,
    /// HTML URL of the created GitHub issue.
    pub html_url: String,
}

/// Result of mirroring unlinked requirements into GitHub Issues.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MirrorReport {
    /// Newly created GitHub issues.
    pub created: Vec<MirroredIssue>,
    /// Requirements skipped because they already have a link to this repository.
    pub skipped: usize,
    /// Ready-to-submit `Op::SetExternalRefs` ops linking each created issue.
    pub ops: Vec<Op>,
}

/// Mirrors all requirements in `project` that do not yet link to
/// `config.owner/config.repo` into GitHub Issues and returns the ops to link them.
///
/// # Errors
///
/// Returns [`BridgeError`] on invalid config, transport failure, or non-2xx response.
pub async fn mirror_requirements_to_github<H: HttpClient>(
    http: &H,
    config: &GitHubBridgeConfig,
    project: &Project,
    actor: &str,
    now_ms: u64,
) -> Result<MirrorReport, BridgeError> {
    let base = config.api_base_url.trim().trim_end_matches('/');
    let valid_url = (base.starts_with("https://") && base.len() > "https://".len())
        || (base.starts_with("http://") && is_loopback_url(base));
    if !valid_url
        || config.owner.trim().is_empty()
        || config.repo.trim().is_empty()
        || config.github_token.trim().is_empty()
    {
        return Err(BridgeError::InvalidConfig(
            "api_base_url (https or loopback), owner, repo, and github_token are required",
        ));
    }
    let repo_marker = format!("/{}/{}/issues/", config.owner, config.repo);
    let endpoint = format!("{base}/repos/{}/{}/issues", config.owner, config.repo);

    let mut created = Vec::new();
    let mut skipped = 0_usize;
    let mut ops = Vec::new();

    for (req_id, el) in project.elements(ElementKind::Requirement) {
        let target = ElementRef::Element(req_id);
        let existing = project.external_refs(target);
        if existing.iter().any(|r| r.url.contains(&repo_marker)) {
            skipped += 1;
            continue;
        }
        let vid = project.element_visual_id(req_id).unwrap_or_default();
        let title = if vid.is_empty() {
            el.name().to_owned()
        } else {
            format!("{vid}: {}", el.name())
        };
        let desc = project.description(target).unwrap_or_default();
        let body_text = format!("Mirrored from AegisTARA requirement `{req_id}`.\n\n{desc}");
        let payload = serde_json::to_vec(&json!({
            "title": title,
            "body": body_text,
            "labels": ["aegis-tara", "requirement"]
        }))
        .map_err(|_| BridgeError::InvalidConfig("failed to serialize payload"))?;

        let req = HttpRequest {
            method: "POST",
            url: endpoint.clone(),
            headers: vec![
                ("accept", "application/vnd.github+json".to_owned()),
                ("content-type", "application/json".to_owned()),
                ("authorization", format!("Bearer {}", config.github_token)),
                ("user-agent", "aegis-tara-github-bridge/0.1".to_owned()),
            ],
            body: payload,
        };
        let resp = http
            .send(req)
            .await
            .map_err(|e| BridgeError::Transport(e.to_string()))?;
        if !(200..300).contains(&resp.status) {
            return Err(BridgeError::Remote {
                status: resp.status,
            });
        }
        let gh: CreatedGitHubIssue =
            serde_json::from_slice(&resp.body).map_err(|_| BridgeError::Remote {
                status: resp.status,
            })?;
        let key = format!("GH-#{}", gh.number);
        let mut refs = existing.to_vec();
        refs.push(ExternalRef {
            system: ExternalSystem::Url,
            key: Arc::from(key.as_str()),
            title: Arc::from(title.as_str()),
            url: Arc::from(gh.html_url.as_str()),
            synced_ms: Some(now_ms),
        });
        ops.push(Op::SetExternalRefs {
            target,
            refs: Arc::from(refs),
            provenance: Provenance::human(actor, now_ms),
        });
        created.push(MirroredIssue {
            requirement_id: req_id,
            number: gh.number,
            html_url: gh.html_url,
        });
    }

    Ok(MirrorReport {
        created,
        skipped,
        ops,
    })
}

#[derive(Deserialize)]
struct CreatedGitHubIssue {
    number: u64,
    html_url: String,
}
