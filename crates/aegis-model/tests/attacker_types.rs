//! Attacker types in methodology packs (APL-07, slice 139a).

use aegis_model::{Limit, MAX_ATTACKER_TYPES, Methodology, MethodologyError, PackError};

/// A minimal valid pack; `{extra}` is spliced in before `"properties"`.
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

const TWO: &str = r#""attacker_types": [{"key": "insider", "label": "Insider"}, {"key": "remote", "label": "Remote"}],"#;

#[test]
fn a_pack_with_attacker_types_resolves_keys_and_labels() {
    let text = pack(&format!(
        r#"{TWO} "translations": {{"ja": {{"attacker_types": {{"insider": "内部関係者"}}}}}},"#
    ));
    let m = read(&text).expect("valid");
    assert_eq!(m.attacker_type_count(), 2);
    assert_eq!(m.attacker_types().len(), 2);
    let insider = m.attacker_type("insider").expect("insider");
    let remote = m.attacker_type("remote").expect("remote");
    assert_eq!((insider.index(), remote.index()), (0, 1));
    assert_eq!(m.attacker_type_key(remote), Some("remote"));
    assert_eq!(m.attacker_type_label(insider), Some("Insider"));
    assert_eq!(
        m.attacker_type_label_for_lang(insider, "ja"),
        Some("内部関係者")
    );
    assert_eq!(m.attacker_type_label_for_lang(remote, "ja"), Some("Remote"));
    assert_eq!(
        m.attacker_type_label_for_lang(insider, "de"),
        Some("Insider")
    );
    assert_eq!(m.attacker_type("nobody"), None);
}

#[test]
fn a_duplicate_attacker_type_key_is_refused() {
    let text = pack(
        r#""attacker_types": [{"key": "insider", "label": "A"}, {"key": "insider", "label": "B"}],"#,
    );
    match read(&text) {
        Err(PackError::Methodology(MethodologyError::DuplicateAttackerType(k))) => {
            assert_eq!(&*k, "insider");
        }
        other => panic!("expected DuplicateAttackerType, got {other:?}"),
    }
}

#[test]
fn more_than_the_cap_is_refused_by_the_decoder() {
    let entries: Vec<String> = (0..=MAX_ATTACKER_TYPES)
        .map(|i| format!(r#"{{"key": "a{i}", "label": "A{i}"}}"#))
        .collect();
    let text = pack(&format!(r#""attacker_types": [{}],"#, entries.join(", ")));
    match read(&text) {
        Err(PackError::LimitExceeded(Limit::AttackerTypes { max })) => {
            assert_eq!(max, 32);
        }
        other => panic!("expected the attacker type limit, got {other:?}"),
    }
    // Exactly at the cap still loads.
    let text = pack(&format!(
        r#""attacker_types": [{}],"#,
        entries[..MAX_ATTACKER_TYPES].join(", ")
    ));
    assert_eq!(read(&text).map(|m| m.attacker_type_count()).ok(), Some(32));
}

#[test]
fn an_unknown_field_in_an_entry_is_refused() {
    let text = pack(r#""attacker_types": [{"key": "insider", "label": "Insider", "x": 1}],"#);
    assert!(matches!(read(&text), Err(PackError::Decode { .. })));
}

/// The pack check treats a translation of an undeclared attacker type key
/// exactly as it treats one of an undeclared attack type key.
#[test]
fn a_translation_of_an_undeclared_key_matches_attack_types() {
    let outcome = |list: &str, extra: &str| {
        let text = pack(&format!(
            r#"{extra} "translations": {{"ja": {{"{list}": {{"ghost": "幽霊"}}}}}},"#
        ));
        read(&text).map(|_| ()).map_err(|e| e.to_string())
    };
    let attack = outcome(
        "attack_types",
        r#""attack_types": [{"key": "a", "label": "A"}],"#,
    );
    let attacker = outcome("attacker_types", TWO);
    assert_eq!(attacker, attack);
    // A translation key that is not a valid key is refused by both.
    let bad = |list: &str| {
        let text = pack(&format!(
            r#""translations": {{"ja": {{"{list}": {{"Bad Key": "x"}}}}}},"#
        ));
        read(&text).map(|_| ()).map_err(|e| e.to_string())
    };
    assert!(bad("attacker_types").is_err());
    assert_eq!(bad("attacker_types"), bad("attack_types"));
}

#[test]
fn a_pack_without_the_list_has_none() {
    let m = read(&pack("")).expect("valid");
    assert_eq!(m.attacker_type_count(), 0);
    assert_eq!(m.attacker_types().count(), 0);
    assert_eq!(m.attacker_type("insider"), None);
}

#[test]
fn packs_without_attacker_types_keep_their_digest() {
    let m = Methodology::eu_cra().expect("built-in");
    assert_eq!(
        m.pack_digest(),
        "sha256:edc7c3167a254744362c472cf1c367b7c1e2f13d3e7edb9d80b94f76e57f03e9"
    );
}

#[test]
fn the_builtin_iso_pack_ships_four_attacker_types() {
    let m = Methodology::iso21434_r155().expect("built-in");
    assert_eq!(m.attacker_type_count(), 4);
    let want = [
        ("insider", "Insider", "内部関係者"),
        ("vehicle-owner", "Vehicle owner", "車両所有者"),
        ("remote-hacker", "Remote hacker", "リモートハッカー"),
        ("organised-crime", "Organised crime", "組織犯罪"),
    ];
    for (i, (key, en, ja)) in want.into_iter().enumerate() {
        let t = m.attacker_type(key).expect("declared");
        assert_eq!(t.index(), i);
        assert_eq!(m.attacker_type_key(t), Some(key));
        assert_eq!(m.attacker_type_label(t), Some(en));
        assert_eq!(m.attacker_type_label_for_lang(t, "ja"), Some(ja));
    }
}
