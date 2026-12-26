//! Element text translation through [`AiGateway`] into content language fields
//! for human review (AI-09, 093).

use std::sync::Arc;

use aegis_auth::http::HttpClient;
use aegis_model::{ElementRef, Op, Provenance};

use super::prompt::{Field, Language, Prompt, codes, spelled};
use super::{AiFeature, AiGateway, AiGatewayError, AiRequest, AiResponse};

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
}

/// Translates `target`'s description into `target_lang` through `gateway`,
/// returning a [`TranslationProposal`] for human review without modifying
/// the project. A translation has the numbers, the IDs and the paragraphs of
/// its source.
///
/// # Errors
///
/// Returns [`AiGatewayError::InvalidInput`] if `target_lang` is empty/invalid
/// or `target` has no source description, or any gateway error.
pub async fn translate_element_description<H: HttpClient>(
    gateway: &AiGateway<H>,
    request: AiRequest<'_>,
    target: ElementRef,
    target_lang: &str,
) -> Result<AiResponse<TranslationProposal>, AiGatewayError> {
    let lang = target_lang.trim();
    if lang.is_empty()
        || lang.len() > 16
        || !lang.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err(AiGatewayError::InvalidInput("invalid target language tag"));
    }
    let project = request.project;
    let source = project
        .description(target)
        .filter(|s| !s.trim().is_empty())
        .ok_or(AiGatewayError::InvalidInput(
            "element has no source description to translate",
        ))?;
    let language = Language::of_tag(lang);
    let prompt = Prompt {
        feature: AiFeature::Translation,
        data: format!("Language: {}\nText:\n{source}", language.name),
        fields: vec![Field::new("translated_text")],
        language,
        quotable: source.to_owned(),
        citations: project.visual_id(target).into_iter().collect(),
    };
    gateway
        .invoke(request, &prompt, |texts| {
            let translated_text = texts["translated_text"].clone();
            // `prompt::check` already refused every number the source lacks.
            let mut kept = codes(&translated_text);
            kept.extend(spelled(&translated_text));
            if let Some(lost) = codes(source).difference(&kept).next() {
                return Err(AiGatewayError::LostInTranslation(lost.clone()));
            }
            // ponytail: finds a dropped paragraph, not a dropped sentence;
            // that is for the reviewer, who sees both texts.
            let filled = |s: &&str| !s.trim().is_empty();
            let wanted = source.split("\n\n").filter(filled).count();
            let got = translated_text.lines().filter(filled).count();
            if got < wanted {
                return Err(AiGatewayError::LostInTranslation(format!(
                    "{} of {wanted} paragraphs",
                    wanted - got
                )));
            }
            let op = Op::SetDescriptionTranslation {
                target,
                lang: Arc::from(lang),
                text: Arc::from(translated_text.as_str()),
                provenance: Provenance::ai(Arc::clone(&request.principal.subject), request.now_ms),
            };
            Ok(TranslationProposal {
                target,
                lang: lang.to_owned(),
                translated_text,
                op,
            })
        })
        .await
}
