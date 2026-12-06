//! AI Wave 1 features built on [`AiGateway`] (AI-07, 091):
//!
//! - Damage scenario writer
//! - Threat suggestions with STRIDE category and catalog/element citations
//! - Rating rationale text
//! - Report summary wording with deterministic engine number verification

use aegis_auth::http::HttpClient;
use aegis_model::{ElementKind, Project};

use crate::access::Access;
use crate::auth::Principal;
use crate::ids::ProjectId;

use super::context::{FieldType, OutputSchema};
use super::{AiFeature, AiGateway, AiGatewayError, ProjectClassification};

/// Drafted damage scenario proposal (AI-07).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DamageDraft {
    /// Proposed damage scenario title.
    pub title: String,
    /// Proposed damage scenario description.
    pub description: String,
    /// Verified element citations.
    pub citations: Vec<String>,
    /// Audit log entry ID for recording human accept/reject.
    pub audit_id: u64,
}

/// One suggested threat scenario with STRIDE category and catalog reference (AI-07).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreatSuggestion {
    /// Proposed threat scenario name.
    pub name: String,
    /// STRIDE category (e.g. `"Spoofing"`, `"Tampering"`).
    pub stride_category: String,
    /// Catalog citation (e.g. `"UN-R155-4.3.1"` or `"CAPEC-151"`).
    pub catalog_ref: String,
    /// Brief rationale.
    pub rationale: String,
}

/// Set of threat suggestions returned by [`suggest_threats`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreatSuggestionsDraft {
    /// Suggested threats.
    pub suggestions: Vec<ThreatSuggestion>,
    /// Verified element citations.
    pub citations: Vec<String>,
    /// Audit log entry ID.
    pub audit_id: u64,
}

/// Drafted rating rationale proposal (AI-07).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RatingRationaleDraft {
    /// Proposed rationale text.
    pub rationale: String,
    /// Verified element citations.
    pub citations: Vec<String>,
    /// Audit log entry ID.
    pub audit_id: u64,
}

/// Deterministic project counts computed directly from `aegis_model::Project`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EngineCounts {
    /// Number of components.
    pub components: usize,
    /// Number of assets.
    pub assets: usize,
    /// Number of damage scenarios.
    pub damage_scenarios: usize,
    /// Number of threat scenarios.
    pub threat_scenarios: usize,
    /// Number of security controls.
    pub controls: usize,
    /// Number of cybersecurity requirements.
    pub requirements: usize,
}

impl EngineCounts {
    /// Computes exact counts directly from `project`.
    #[must_use]
    pub fn from_project(project: &Project) -> Self {
        Self {
            components: project.component_count(),
            assets: project.asset_count(),
            damage_scenarios: project.damage_scenario_count(),
            threat_scenarios: project.threat_scenario_count(),
            controls: project.security_control_count(),
            requirements: project.element_count(ElementKind::Requirement),
        }
    }
}

/// Drafted report executive summary verified against [`EngineCounts`] (AI-07).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportSummaryDraft {
    /// Verified executive summary wording.
    pub summary: String,
    /// Exact engine counts that matched the draft.
    pub engine_counts: EngineCounts,
    /// Verified element citations.
    pub citations: Vec<String>,
    /// Audit log entry ID.
    pub audit_id: u64,
}

/// Drafts a damage scenario proposal grounded in readable project context.
///
/// # Errors
///
/// Returns [`AiGatewayError`] if the gateway refuses or output fails validation.
#[allow(clippy::too_many_arguments)]
pub async fn draft_damage_scenario<H: HttpClient>(
    gateway: &AiGateway<H>,
    principal: &Principal,
    project_id: ProjectId,
    classification: ProjectClassification,
    project: &Project,
    access: &Access,
    asset_hint: &str,
    now_ms: u64,
) -> Result<DamageDraft, AiGatewayError> {
    let schema = OutputSchema {
        required_fields: vec![
            ("title".into(), FieldType::NonEmptyString),
            ("description".into(), FieldType::NonEmptyString),
        ],
        require_citations: true,
    };
    let prompt = format!(
        "Draft one ISO/SAE 21434 damage scenario for asset '{asset_hint}'. Return JSON with fields: title, description, citations."
    );
    let resp = gateway
        .invoke_with_prompt_version(
            principal,
            project_id,
            classification,
            AiFeature::DamageWriter,
            project,
            access,
            &prompt,
            "wave1-damage-v1",
            &schema,
            now_ms,
        )
        .await?;
    Ok(DamageDraft {
        title: resp.output["title"].as_str().unwrap_or_default().to_owned(),
        description: resp.output["description"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        citations: resp.citations,
        audit_id: resp.audit_id,
    })
}

/// Suggests threat scenarios with STRIDE categories and catalog citations.
///
/// # Errors
///
/// Returns [`AiGatewayError`] if the gateway refuses or output fails validation.
#[allow(clippy::too_many_arguments)]
pub async fn suggest_threats<H: HttpClient>(
    gateway: &AiGateway<H>,
    principal: &Principal,
    project_id: ProjectId,
    classification: ProjectClassification,
    project: &Project,
    access: &Access,
    scope_hint: &str,
    now_ms: u64,
) -> Result<ThreatSuggestionsDraft, AiGatewayError> {
    let schema = OutputSchema {
        required_fields: vec![("threats".into(), FieldType::ObjectArray)],
        require_citations: true,
    };
    let prompt = format!(
        "Suggest threat scenarios for '{scope_hint}'. Return JSON with fields: threats (array of {{name, stride_category, catalog_ref, rationale}}), citations."
    );
    let resp = gateway
        .invoke_with_prompt_version(
            principal,
            project_id,
            classification,
            AiFeature::ThreatSuggestions,
            project,
            access,
            &prompt,
            "wave1-threats-v1",
            &schema,
            now_ms,
        )
        .await?;
    let mut suggestions = Vec::new();
    for item in resp.output["threats"]
        .as_array()
        .ok_or(AiGatewayError::SchemaViolation("threats must be an array"))?
    {
        let str_field = |k: &str| {
            item.get(k)
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .ok_or(AiGatewayError::SchemaViolation(
                    "threat suggestion missing required string field",
                ))
        };
        suggestions.push(ThreatSuggestion {
            name: str_field("name")?,
            stride_category: str_field("stride_category")?,
            catalog_ref: str_field("catalog_ref")?,
            rationale: str_field("rationale")?,
        });
    }
    if suggestions.is_empty() {
        return Err(AiGatewayError::SchemaViolation(
            "threats array must not be empty",
        ));
    }
    Ok(ThreatSuggestionsDraft {
        suggestions,
        citations: resp.citations,
        audit_id: resp.audit_id,
    })
}

/// Drafts a feasibility or impact rating rationale citing project elements.
///
/// # Errors
///
/// Returns [`AiGatewayError`] if the gateway refuses or output fails validation.
#[allow(clippy::too_many_arguments)]
pub async fn draft_rating_rationale<H: HttpClient>(
    gateway: &AiGateway<H>,
    principal: &Principal,
    project_id: ProjectId,
    classification: ProjectClassification,
    project: &Project,
    access: &Access,
    subject_hint: &str,
    now_ms: u64,
) -> Result<RatingRationaleDraft, AiGatewayError> {
    let schema = OutputSchema {
        required_fields: vec![("rationale".into(), FieldType::NonEmptyString)],
        require_citations: true,
    };
    let prompt = format!(
        "Draft a concise ISO/SAE 21434 rating rationale for '{subject_hint}'. Return JSON with fields: rationale, citations."
    );
    let resp = gateway
        .invoke_with_prompt_version(
            principal,
            project_id,
            classification,
            AiFeature::RatingRationale,
            project,
            access,
            &prompt,
            "wave1-rationale-v1",
            &schema,
            now_ms,
        )
        .await?;
    Ok(RatingRationaleDraft {
        rationale: resp.output["rationale"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        citations: resp.citations,
        audit_id: resp.audit_id,
    })
}

/// Drafts report summary wording and verifies every reported count against
/// the deterministic engine's [`EngineCounts`] (AI-07).
///
/// # Errors
///
/// Returns [`AiGatewayError::EngineNumberMismatch`] if any reported count in
/// `counts` disagrees with the project's exact counts.
#[allow(clippy::too_many_arguments)]
pub async fn draft_report_summary<H: HttpClient>(
    gateway: &AiGateway<H>,
    principal: &Principal,
    project_id: ProjectId,
    classification: ProjectClassification,
    project: &Project,
    access: &Access,
    now_ms: u64,
) -> Result<ReportSummaryDraft, AiGatewayError> {
    let expected = EngineCounts::from_project(project);
    let schema = OutputSchema {
        required_fields: vec![("summary".into(), FieldType::NonEmptyString)],
        require_citations: true,
    };
    let prompt = format!(
        "Draft an executive TARA report summary. Exact engine counts: components={}, assets={}, damage_scenarios={}, threat_scenarios={}, controls={}, requirements={}. Return JSON with fields: summary, citations, and counts (object with those integer fields).",
        expected.components,
        expected.assets,
        expected.damage_scenarios,
        expected.threat_scenarios,
        expected.controls,
        expected.requirements,
    );
    let resp = gateway
        .invoke_with_prompt_version(
            principal,
            project_id,
            classification,
            AiFeature::ReportSummary,
            project,
            access,
            &prompt,
            "wave1-summary-v1",
            &schema,
            now_ms,
        )
        .await?;

    let counts_obj = resp
        .output
        .get("counts")
        .and_then(serde_json::Value::as_object)
        .ok_or(AiGatewayError::SchemaViolation(
            "report summary must include counts object for engine verification",
        ))?;
    let checks = [
        ("components", expected.components),
        ("assets", expected.assets),
        ("damage_scenarios", expected.damage_scenarios),
        ("threat_scenarios", expected.threat_scenarios),
        ("controls", expected.controls),
        ("requirements", expected.requirements),
    ];
    for (field, want) in checks {
        let got = counts_obj
            .get(field)
            .and_then(serde_json::Value::as_u64)
            .ok_or(AiGatewayError::SchemaViolation(
                "counts object missing integer field",
            ))?;
        if got != want as u64 {
            return Err(AiGatewayError::EngineNumberMismatch(format!(
                "{field}: AI reported {got}, engine computed {want}"
            )));
        }
    }

    Ok(ReportSummaryDraft {
        summary: resp.output["summary"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        engine_counts: expected,
        citations: resp.citations,
        audit_id: resp.audit_id,
    })
}
