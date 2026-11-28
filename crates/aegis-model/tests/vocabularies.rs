//! Pack word lists for trace relations and verifications (TRC-02, TRC-03).

use std::sync::Arc;

use aegis_model::{
    AttrValue, ElementId, ElementKind, ElementRef, GoalId, LintCode, MAX_VOCABULARY_ENTRIES,
    Methodology, MethodologyDef, MethodologyError, Op, PackError, Project, Provenance, TraceLink,
    Vocabulary,
};

/// A minimal valid pack with `extra` before `"properties"`.
fn pack(extra: &str) -> String {
    format!(
        r#"{{
"format": "aegis-methodology-pack",
"version": 1,
"methodology": {{
"key": "tiny", "version": "1", "label": "Tiny",
"impact_categories": [{{"key": "harm", "label": "Harm", "levels": [{{"key": "low", "label": "Low"}}, {{"key": "high", "label": "High"}}], "risk_matrix": [["low", "high"], ["high", "high"]]}}],
{extra}"properties": [{{"key": "i", "label": "I"}}],
"threat_categories": [{{"key": "t", "label": "T", "violates": ["i"]}}],
"catalog_schemes": [{{"key": "s", "label": "S", "syntax": {{"prefix": "", "required": 1, "segments": [{{"min": 1, "max": 9}}]}}}}], "feasibility_levels": [{{"key": "low", "label": "Low"}}, {{"key": "high", "label": "High"}}], "risk_levels": [{{"key": "low", "label": "Low"}}, {{"key": "high", "label": "High"}}]
}}
}}
"#
    )
}

fn read(text: &str) -> Result<Methodology, PackError> {
    Methodology::read_pack(text.as_bytes())
}

const LISTS: &str = r#""trace_relations": [{"key": "derived-from", "label": "Derived from"}],
"verification_methods": [{"key": "test", "label": "Test"}, {"key": "review", "label": "Review"}],
"verification_results": [{"key": "passed", "label": "Passed"}],
"translations": {"ja": {"verification_methods": {"test": "試験"}}},"#;

#[test]
fn a_pack_declares_word_lists_with_translations() {
    let m = read(&pack(LISTS)).expect("valid");
    let method = Vocabulary::VerificationMethod;
    assert_eq!(m.vocabulary(method).len(), 2);
    assert_eq!(m.vocabulary_label(method, "test", "en"), Some("Test"));
    assert_eq!(m.vocabulary_label(method, "test", "ja"), Some("試験"));
    assert_eq!(m.vocabulary_label(method, "review", "ja"), Some("Review"));
    assert_eq!(m.vocabulary_label(method, "other", "en"), None);
    assert!(m.vocabulary_allows(method, "review"));
    assert!(!m.vocabulary_allows(method, "other"));

    let def = MethodologyDef::read_pack(pack(LISTS).as_bytes()).expect("definition");
    let mut written = Vec::new();
    def.write_pack(&mut written).expect("writes");
    let again = Methodology::read_pack(written.as_slice()).expect("reads back");
    assert_eq!(again, m, "the written pack keeps the lists");

    let free = read(&pack("")).expect("valid");
    assert!(free.vocabulary(method).is_empty());
    assert!(free.vocabulary_allows(method, "anything"));
}

#[test]
fn bad_word_lists_are_refused() {
    let twice =
        r#""verification_results": [{"key": "ok", "label": "A"}, {"key": "ok", "label": "B"}],"#;
    assert!(matches!(
        read(&pack(twice)),
        Err(PackError::Methodology(
            MethodologyError::DuplicateVocabularyEntry(_)
        ))
    ));
    let many: Vec<String> = (0..=MAX_VOCABULARY_ENTRIES)
        .map(|i| format!(r#"{{"key": "k{i}", "label": "L"}}"#))
        .collect();
    assert!(
        read(&pack(&format!(
            r#""trace_relations": [{}],"#,
            many.join(",")
        )))
        .is_err()
    );
    let blank = r#""trace_relations": [{"key": "a", "label": " "}],"#;
    assert!(read(&pack(blank)).is_err());
}

#[test]
fn values_outside_a_declared_list_are_warned_about() {
    let m = Arc::new(read(&pack(LISTS)).expect("valid"));
    let mut p = Project::new(Arc::clone(&m));
    let who = Provenance::human("mira", 1);
    let (verification, goal, requirement) =
        (ElementId::new_v7(), GoalId::new_v7(), ElementId::new_v7());
    let set = |value: &str| Op::SetElementAttribute {
        id: verification,
        key: "method".into(),
        value: Some(AttrValue::Text(value.into())),
        provenance: Provenance::human("mira", 1),
    };
    let link = |kind: &str, p: &Project| Op::SetTraceLink {
        from: ElementRef::Element(requirement),
        to: ElementRef::Goal(goal),
        link: Some(TraceLink {
            kind: kind.into(),
            confirmed: p.source_stamp(ElementRef::Element(requirement)),
        }),
        provenance: Provenance::human("mira", 2),
    };
    for op in [
        Op::AddElement {
            id: verification,
            kind: ElementKind::Verification,
            name: "Pen test".into(),
            provenance: who.clone(),
        },
        Op::AddElement {
            id: requirement,
            kind: ElementKind::Requirement,
            name: "Sign".into(),
            provenance: who.clone(),
        },
        Op::AddCybersecurityGoal {
            id: goal,
            name: "Authentic".into(),
            controls: Vec::new(),
            provenance: who,
        },
        set("test"),
    ] {
        p.apply(op).expect("applies");
    }
    p.apply(link("derived-from", &p)).expect("link");
    let undeclared = |p: &Project| {
        p.lint()
            .into_iter()
            .filter(|f| {
                matches!(
                    f.code(),
                    LintCode::UndeclaredVerificationValue { .. }
                        | LintCode::UndeclaredTraceRelation { .. }
                )
            })
            .count()
    };
    assert_eq!(undeclared(&p), 0);
    p.apply(set("guess")).expect("free text is still stored");
    p.apply(link("copied-from", &p)).expect("any key is stored");
    assert_eq!(undeclared(&p), 2);
}
