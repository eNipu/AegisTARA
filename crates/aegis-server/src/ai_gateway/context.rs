//! Permission-bounded project context builder, JSON schema validation, and
//! citation verification for the AI gateway (AI-04).

use std::collections::BTreeSet;

use aegis_model::{ElementKind, Project};
use serde_json::Value;

use super::AiGatewayError;

/// Maximum number of elements serialized into one AI prompt context.
pub const MAX_CONTEXT_ITEMS: usize = 64;

/// Maximum total characters in the rendered context text.
pub const MAX_CONTEXT_CHARS: usize = 16_000;

/// A bounded snapshot of readable project facts and their valid citation IDs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextBundle {
    /// Canonical element IDs present in this context (e.g. `"C01"`, `"A01"`, `"TS01"`).
    pub allowed_citations: BTreeSet<String>,
    /// Compact plain-text summary sent to the model.
    pub rendered: String,
}

/// Builds a bounded [`ContextBundle`] from `project`.
///
/// The caller must already have been authorized for `Permission::Read` on the
/// project before calling this function.
#[must_use]
pub fn build_context(project: &Project) -> ContextBundle {
    let mut allowed = BTreeSet::new();
    let mut lines = Vec::new();
    let mut count = 0_usize;

    let mut push = |id: String, kind: &str, name: &str| {
        if id.is_empty() || count >= MAX_CONTEXT_ITEMS {
            return;
        }
        allowed.insert(id.clone());
        lines.push(format!("[{id}] ({kind}) {name}"));
        count += 1;
    };

    for (idx, _, c) in project.components() {
        let vid = project.component_visual_id(idx).unwrap_or_default();
        push(vid, "component", c.name());
    }
    for (idx, _, a) in project.assets() {
        let vid = project.asset_visual_id(idx).unwrap_or_default();
        push(vid, "asset", a.name());
    }
    for (idx, _, d) in project.damage_scenarios() {
        let vid = project.damage_scenario_visual_id(idx).unwrap_or_default();
        push(vid, "damage", d.name());
    }
    for (idx, _, t) in project.threat_scenarios() {
        let vid = project.threat_scenario_visual_id(idx).unwrap_or_default();
        push(vid, "threat", t.name());
    }
    for (id, el) in project.elements(ElementKind::Requirement) {
        let vid = project.element_visual_id(id).unwrap_or_default();
        push(vid, "requirement", el.name());
    }
    for (idx, _, sc) in project.security_controls() {
        let vid = project.security_control_visual_id(idx).unwrap_or_default();
        push(vid, "control", sc.name());
    }

    let mut rendered = lines.join("\n");
    if rendered.chars().count() > MAX_CONTEXT_CHARS {
        rendered = rendered.chars().take(MAX_CONTEXT_CHARS).collect();
    }
    ContextBundle {
        allowed_citations: allowed,
        rendered,
    }
}

/// Expected JSON type for a top-level field in an AI response schema.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldType {
    /// Non-empty string.
    NonEmptyString,
    /// JSON array of strings.
    StringArray,
    /// JSON array of objects.
    ObjectArray,
}

/// Minimal strict schema for structured AI outputs (AI-04).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputSchema {
    /// Required top-level fields and their expected JSON types.
    pub required_fields: Vec<(String, FieldType)>,
    /// Whether a top-level `citations` string array must be present and non-empty.
    pub require_citations: bool,
}

/// Validates `value` against `schema` and checks that every entry in
/// `value["citations"]` exists in `allowed_citations`.
///
/// # Errors
///
/// Returns [`AiGatewayError::SchemaViolation`] or
/// [`AiGatewayError::InvalidCitations`].
pub fn validate_output(
    value: &Value,
    schema: &OutputSchema,
    allowed_citations: &BTreeSet<String>,
) -> Result<Vec<String>, AiGatewayError> {
    let obj = value.as_object().ok_or(AiGatewayError::SchemaViolation(
        "output must be a JSON object",
    ))?;
    for (name, ty) in &schema.required_fields {
        let field = obj
            .get(name)
            .ok_or(AiGatewayError::SchemaViolation("missing required field"))?;
        let ok = match ty {
            FieldType::NonEmptyString => field.as_str().is_some_and(|s| !s.trim().is_empty()),
            FieldType::StringArray => field
                .as_array()
                .is_some_and(|arr| arr.iter().all(Value::is_string)),
            FieldType::ObjectArray => field
                .as_array()
                .is_some_and(|arr| arr.iter().all(Value::is_object)),
        };
        if !ok {
            return Err(AiGatewayError::SchemaViolation(
                "field does not match expected schema type",
            ));
        }
    }

    let mut citations = Vec::new();
    if let Some(raw_cites) = obj.get("citations") {
        let arr = raw_cites.as_array().ok_or(AiGatewayError::SchemaViolation(
            "citations must be an array",
        ))?;
        for item in arr {
            let s = item
                .as_str()
                .ok_or(AiGatewayError::SchemaViolation("citation must be a string"))?;
            citations.push(s.to_owned());
        }
    }
    if schema.require_citations && citations.is_empty() {
        return Err(AiGatewayError::InvalidCitations(vec![
            "(missing citations)".into(),
        ]));
    }
    let unresolved: Vec<String> = citations
        .iter()
        .filter(|c| !allowed_citations.contains(*c))
        .cloned()
        .collect();
    if !unresolved.is_empty() {
        return Err(AiGatewayError::InvalidCitations(unresolved));
    }
    Ok(citations)
}
