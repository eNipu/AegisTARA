use std::collections::{BTreeMap, BTreeSet};

use aegis_model::GateKind;
use aegis_model::library::company::{
    MAX_COMPANY_ITEM_BYTES, MAX_COMPANY_SLOTS, PACK_ID, bind_slots, make_pack, slot_keys,
};
use aegis_model::library::{
    Facet, ItemKind, ItemNode, LibraryError, LibraryItem, LibraryPack, MAX_LIBRARY_ITEM_DEPTH,
    MAX_LIBRARY_ITEM_NODES, SystemTemplate,
};

const ID: &str = "9522d637-3c72-4a05-ac44-e7264c79421b";

fn node(label: impl Into<String>) -> ItemNode {
    ItemNode {
        label: label.into(),
        gate: None,
        feasibility: None,
        attack_type: None,
        children: Vec::new(),
        needs: Vec::new(),
        key: None,
    }
}

fn gate(children: Vec<ItemNode>) -> ItemNode {
    ItemNode {
        gate: Some(GateKind::Or),
        children,
        ..node("Root")
    }
}

fn item(kind: ItemKind, tree: ItemNode) -> LibraryItem {
    LibraryItem {
        id: "original".into(),
        kind,
        name: "Example".into(),
        tree,
        facets: BTreeMap::new(),
        aliases: Vec::new(),
        tags: Vec::new(),
        notes: String::new(),
        system: None,
    }
}

#[test]
fn pack_metadata_and_encoded_byte_limit() {
    let mut tree = item(
        ItemKind::Tree,
        gate(vec![node("a".repeat(230)); MAX_LIBRARY_ITEM_NODES - 1]),
    );
    let sources = "Internal threat model";
    let base = make_pack(ID, tree.clone(), sources).expect("base pack");
    tree.notes =
        "x".repeat(MAX_COMPANY_ITEM_BYTES - base.to_bytes().len() - r#","notes":"""#.len());
    let exact = make_pack(ID, tree.clone(), sources).expect("exactly 64 KiB");
    assert_eq!(exact.to_bytes().len(), MAX_COMPANY_ITEM_BYTES);
    assert_eq!(
        LibraryPack::from_bytes(&exact.to_bytes()),
        Ok(exact.clone())
    );
    assert_eq!(exact.id(), PACK_ID);
    assert_eq!(exact.title(), "Company library");
    assert_eq!(exact.pack_version(), "1");
    assert_eq!(exact.license(), "Company internal");
    assert_eq!(exact.sources(), sources);
    assert_eq!(exact.items()[0].id, ID);
    tree.notes.push('x');
    assert_eq!(
        make_pack(ID, tree, sources),
        Err(LibraryError::Limit("company pack exceeds 64 KiB"))
    );
}

#[test]
fn normal_node_and_depth_limits_still_apply() {
    let mut wide = item(
        ItemKind::Tree,
        gate(vec![node("Step"); MAX_LIBRARY_ITEM_NODES - 1]),
    );
    assert!(make_pack(ID, wide.clone(), "").is_ok());
    wide.tree.children.push(node("One more"));
    assert_eq!(
        make_pack(ID, wide, ""),
        Err(LibraryError::Limit("too many nodes in an item"))
    );
    let root = (1..MAX_LIBRARY_ITEM_DEPTH).fold(node("Step"), |child, _| gate(vec![child]));
    assert!(make_pack(ID, item(ItemKind::Tree, root.clone()), "").is_ok());
    assert_eq!(
        make_pack(ID, item(ItemKind::Tree, gate(vec![root])), ""),
        Err(LibraryError::Limit("an item's tree is too deep"))
    );
}

#[test]
fn company_facet_limits_and_ineligible_items() {
    let leaf = item(ItemKind::Leaf, node("Step"));
    for facet in [Facet::Interface, Facet::Asset, Facet::Attack] {
        let mut candidate = leaf.clone();
        candidate.facets.insert(facet, vec!["a".into(); 8]);
        assert!(make_pack(ID, candidate.clone(), "").is_ok());
        candidate
            .facets
            .get_mut(&facet)
            .expect("facet")
            .push("b".into());
        assert_eq!(
            make_pack(ID, candidate, ""),
            Err(LibraryError::Limit("too many company facet values"))
        );
    }
    let mut needed = leaf;
    needed.tree.needs.push("switch".into());
    assert!(matches!(
        make_pack(ID, needed, ""),
        Err(LibraryError::Invalid(_))
    ));
    let mut system = item(ItemKind::System, node("System"));
    system.system = Some(SystemTemplate {
        properties: Vec::new(),
        components: Vec::new(),
        assets: Vec::new(),
        threats: Vec::new(),
    });
    assert_eq!(
        make_pack(ID, system, ""),
        Err(LibraryError::Invalid(
            "company system items are unsupported"
        ))
    );
}

#[test]
fn template_slots_round_trip_and_bind_once() {
    let mut template = item(
        ItemKind::Template,
        gate(vec![
            node("{{asset}} via {interface} {{asset}}"),
            node("{{target-id}}"),
        ]),
    );
    let pack = make_pack(ID, template.clone(), "").expect("template pack");
    let round_trip = LibraryPack::from_bytes(&pack.to_bytes()).expect("read template pack");
    let values = BTreeMap::from([
        ("asset".into(), "Gateway".into()),
        ("target-id".into(), "A".repeat(64)),
    ]);
    assert_eq!(
        slot_keys(&round_trip.items()[0]),
        Ok(values.keys().cloned().collect())
    );
    let bound = bind_slots(&round_trip.items()[0], &values).expect("bindings");
    assert_eq!(
        bound.tree.children[0].label,
        "Gateway via {interface} Gateway"
    );
    assert_eq!(bound.tree.children[1].label, "A".repeat(64));
    for index in 2..MAX_COMPANY_SLOTS {
        template
            .tree
            .children
            .push(node(format!("{{{{extra-{index}}}}}")));
    }
    assert_eq!(
        slot_keys(&template).expect("exact slot limit").len(),
        MAX_COMPANY_SLOTS
    );
    assert!(make_pack(ID, template.clone(), "").is_ok());
    template.tree.children.push(node("{{one-more}}"));
    assert_eq!(
        make_pack(ID, template, ""),
        Err(LibraryError::Limit("too many company slots"))
    );
}

#[test]
fn reject_bad_slot_syntax_and_bindings() {
    for label in [
        "no slots",
        "{{}}",
        "{{X}}",
        "{{a_b}}",
        "{{1key}}",
        "{{slot}",
        "slot}}",
        "{{{slot}}}",
        "{{slot}}}",
        "{{abcdefghijklmnopqrstuvwxy}}",
    ] {
        assert!(
            matches!(
                make_pack(ID, item(ItemKind::Template, node(label)), ""),
                Err(LibraryError::Invalid(_))
            ),
            "{label}"
        );
    }
    let template = item(ItemKind::Template, node("{{slot}}"));
    let leaf = item(ItemKind::Leaf, node("{built-in}"));
    assert_eq!(slot_keys(&leaf), Ok(BTreeSet::new()));
    assert_eq!(bind_slots(&leaf, &BTreeMap::new()), Ok(leaf.clone()));
    assert!(bind_slots(&leaf, &BTreeMap::from([("slot".into(), "text".into())])).is_err());
    assert!(make_pack(ID, item(ItemKind::Leaf, node("{{slot}}")), "").is_err());
    assert!(bind_slots(&template, &BTreeMap::new()).is_err());
    assert!(
        bind_slots(
            &template,
            &BTreeMap::from([
                ("slot".into(), "text".into()),
                ("extra".into(), "unused".into()),
            ])
        )
        .is_err()
    );
    for value in ["", "{{new}}", "{", "}", "a\nb", "a\u{7f}b"] {
        assert_eq!(
            bind_slots(&template, &BTreeMap::from([("slot".into(), value.into())])),
            Err(LibraryError::Invalid("invalid company slot value"))
        );
    }
    assert_eq!(
        bind_slots(
            &template,
            &BTreeMap::from([("slot".into(), "é".repeat(65))])
        ),
        Err(LibraryError::Limit("company slot value is too long"))
    );
    let long = item(ItemKind::Template, node("{{slot}}".repeat(5)));
    assert_eq!(
        bind_slots(&long, &BTreeMap::from([("slot".into(), "a".repeat(64))])),
        Err(LibraryError::Limit("a node text is too long"))
    );
}
