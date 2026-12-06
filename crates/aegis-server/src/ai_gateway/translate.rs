//! Element text translation through [`AiGateway`] into content language fields
//! for human review (AI-09, 093).

use std::sync::Arc;

use aegis_auth::http::HttpClient;
use aegis_model::{ElementRef, Op, Project, Provenance};

use crate::access::Access;
use crate::auth::Principal;
use crate::ids::ProjectId;

use super::context::{FieldType, OutputSchema};
use super::{AiFeature, AiGateway, AiGatewayError, ProjectClassification};

/// A proposed translation ready for human review before applying to the project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TranslationProposal {
    /// Target element whose description was translated.
    pub target: ElementRef,
    /// Target BCP-47 language tag (e.g. `"ja"`, `"en"`).
    pub lang: String,
    /// Proposed translated text.
    pub translated_text: String,
    /// Ready-to-apply `Op::SetDescriptionTranslation` with `Provenance::ai`.
    pub op: Op,
    /// Audit log entry ID for recording human accept/reject.
    pub audit_id: u64,
}

/// Translates `target`'s description into `target_lang` through `gateway`,
/// returning a [`TranslationProposal`] for human review without modifying
/// `project`.
///
/// # Errors
///
/// Returns [`AiGatewayError::InvalidInput`] if `target_lang` is empty/invalid
/// or `target` has no source description, or any gateway/schema error.
#[allow(clippy::too_many_arguments)]
pub async fn translate_element_description<H: HttpClient>(
    gateway: &AiGateway<H>,
    principal: &Principal,
    project_id: ProjectId,
    classification: ProjectClassification,
    project: &Project,
    access: &Access,
    target: ElementRef,
    target_lang: &str,
    now_ms: u64,
) -> Result<TranslationProposal, AiGatewayError> {
    let lang = target_lang.trim();
    if lang.is_empty()
        || lang.len() > 16
        || !lang.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err(AiGatewayError::InvalidInput("invalid target language tag"));
    }
    let source_text = project
        .description(target)
        .filter(|s| !s.trim().is_empty())
        .ok_or(AiGatewayError::InvalidInput(
            "element has no source description to translate",
        ))?;

    let schema = OutputSchema {
        required_fields: vec![("translated_text".into(), FieldType::NonEmptyString)],
        require_citations: false,
    };
    let prompt = format!(
        "Translate the following automotive cybersecurity TARA text into language '{lang}'. Preserve technical terms and IDs verbatim. Return JSON with field: translated_text.\n\n{source_text}"
    );
    let resp = gateway
        .invoke_with_prompt_version(
            principal,
            project_id,
            classification,
            AiFeature::Translation,
            project,
            access,
            &prompt,
            "translate-v1",
            &schema,
            now_ms,
        )
        .await?;
    let translated_text = resp.output["translated_text"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let op = Op::SetDescriptionTranslation {
        target,
        lang: Arc::from(lang),
        text: Arc::from(translated_text.as_str()),
        provenance: Provenance::ai(Arc::clone(&principal.subject), now_ms),
    };
    Ok(TranslationProposal {
        target,
        lang: lang.to_owned(),
        translated_text,
        op,
        audit_id: resp.audit_id,
    })
}
