//! Pack serialization and strict parsing for `methodology.hide_misuse_cases` (FND-13).

use aegis_model::{Methodology, MethodologyDef};

fn canonical_bytes(def: &MethodologyDef) -> Vec<u8> {
    let mut out = Vec::new();
    def.write_pack(&mut out).expect("write canonical pack");
    out
}

fn with_hide_misuse_cases_raw(raw_value: &str) -> String {
    let base = Methodology::iso21434_r155_pack();
    let needle = "\"key\": \"iso21434-r155\",";
    assert!(base.contains(needle), "expected key field in builtin pack");
    base.replacen(
        needle,
        &format!("{needle}\n    \"hide_misuse_cases\": {raw_value},"),
        1,
    )
}

#[test]
fn omitted_and_explicit_false_produce_identical_canonical_bytes_and_digest() {
    let base_pack = Methodology::iso21434_r155_pack();
    let omitted_def = MethodologyDef::read_pack(base_pack.as_bytes()).expect("omitted decodes");
    assert!(!omitted_def.hide_misuse_cases);

    let explicit_false_json = with_hide_misuse_cases_raw("false");
    let explicit_false_def =
        MethodologyDef::read_pack(explicit_false_json.as_bytes()).expect("explicit false decodes");
    assert!(!explicit_false_def.hide_misuse_cases);

    assert_eq!(omitted_def, explicit_false_def);
    assert_eq!(
        canonical_bytes(&omitted_def),
        canonical_bytes(&explicit_false_def)
    );
    assert_eq!(canonical_bytes(&omitted_def), base_pack.as_bytes());

    let m_omitted = Methodology::new(omitted_def).expect("valid omitted methodology");
    let m_false = Methodology::new(explicit_false_def).expect("valid explicit false methodology");
    assert!(!m_omitted.hides_misuse_cases());
    assert!(!m_false.hides_misuse_cases());
    assert_eq!(m_omitted.pack_digest(), m_false.pack_digest());
}

#[test]
fn true_round_trips_and_changes_pack_digest() {
    let base_pack = Methodology::iso21434_r155_pack();
    let base_m = Methodology::read_pack(base_pack.as_bytes()).expect("base methodology");
    assert!(!base_m.hides_misuse_cases());

    let hidden_json = with_hide_misuse_cases_raw("true");
    let hidden_def = MethodologyDef::read_pack(hidden_json.as_bytes()).expect("true decodes");
    assert!(hidden_def.hide_misuse_cases);

    let canonical = canonical_bytes(&hidden_def);
    let canonical_str = std::str::from_utf8(&canonical).expect("utf-8");
    assert!(canonical_str.contains("\"hide_misuse_cases\": true"));

    let reparsed = MethodologyDef::read_pack(canonical.as_slice()).expect("reparses");
    assert_eq!(reparsed, hidden_def);
    assert!(reparsed.hide_misuse_cases);

    let hidden_m = Methodology::new(reparsed).expect("valid hidden methodology");
    assert!(hidden_m.hides_misuse_cases());
    assert_ne!(hidden_m.pack_digest(), base_m.pack_digest());
}

#[test]
fn string_in_place_of_boolean_is_rejected() {
    for bad in ["\"true\"", "\"false\"", "1", "0"] {
        let json = with_hide_misuse_cases_raw(bad);
        assert!(
            MethodologyDef::read_pack(json.as_bytes()).is_err(),
            "expected non-boolean {bad} to be rejected"
        );
    }
}
