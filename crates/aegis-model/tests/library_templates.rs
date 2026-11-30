//! System templates in library packs (job 211): a `system` item declares
//! integration properties, an item skeleton, assets and threats with a base
//! tree; tree nodes and interfaces say which switches they need. The pack is
//! untrusted, so every rule refuses a bad pack with a named error.

use std::collections::BTreeMap;

use aegis_model::GateKind;
use aegis_model::library::{
    IntegrationProperty, ItemKind, ItemNode, LibraryError, LibraryItem, LibraryPack, PackMeta,
    PropertyValue, SystemTemplate, TemplateAsset, TemplateComponent, TemplateInterface,
    TemplateThreat,
};

fn node(label: &str, gate: Option<GateKind>, children: Vec<ItemNode>) -> ItemNode {
    ItemNode {
        label: label.into(),
        gate,
        feasibility: None,
        attack_type: None,
        children,
        needs: vec![],
        key: None,
    }
}

fn item(id: &str, kind: ItemKind, tree: ItemNode) -> LibraryItem {
    LibraryItem {
        id: id.into(),
        kind,
        name: id.into(),
        aliases: vec![],
        tags: vec![],
        facets: BTreeMap::new(),
        notes: String::new(),
        tree,
        system: None,
    }
}

fn meta() -> PackMeta {
    PackMeta {
        id: "t".into(),
        title: "Templates".into(),
        pack_version: "1.0.0".into(),
        license: "CC0-1.0".into(),
        sources: "Written for the tests.".into(),
    }
}

fn yes_no(key: &str) -> IntegrationProperty {
    IntegrationProperty {
        key: key.into(),
        name: format!("Has {key}"),
        values: vec![],
        on: false,
    }
}

/// A base tree whose OR gate has one child that needs `obd`, and a template
/// using it.
fn valid() -> Vec<LibraryItem> {
    let mut needy = node("Via OBD", None, vec![]);
    needy.needs = vec!["obd".into()];
    let base = item(
        "base",
        ItemKind::Tree,
        node(
            "Take control",
            Some(GateKind::Or),
            vec![needy, node("Via CAN", None, vec![])],
        ),
    );
    let mut t = item("ecu", ItemKind::System, node("ECU", None, vec![]));
    t.system = Some(SystemTemplate {
        properties: vec![IntegrationProperty {
            on: true,
            ..yes_no("obd")
        }],
        components: vec![TemplateComponent {
            name: "ECU".into(),
            interfaces: vec![TemplateInterface {
                name: "Diagnostic port".into(),
                kind: "can".into(),
                needs: vec!["obd".into()],
            }],
        }],
        assets: vec![TemplateAsset {
            name: "Firmware".into(),
            component: "ECU".into(),
            properties: vec!["integrity".into()],
        }],
        threats: vec![TemplateThreat {
            name: "Take control".into(),
            asset: "Firmware".into(),
            category: "tampering".into(),
            tree: Some("base".into()),
        }],
    });
    vec![base, t]
}

fn template(items: &mut [LibraryItem]) -> &mut SystemTemplate {
    items[1].system.as_mut().expect("template")
}

fn refused(items: Vec<LibraryItem>) -> LibraryError {
    LibraryPack::new(meta(), items).expect_err("refused")
}

fn invalid(items: Vec<LibraryItem>, why: &'static str) {
    assert_eq!(refused(items), LibraryError::Invalid(why));
}

#[test]
fn a_valid_template_loads_and_round_trips() {
    let p = LibraryPack::new(meta(), valid()).expect("valid");
    let again = LibraryPack::from_bytes(&p.to_bytes()).expect("reads");
    assert_eq!(again, p);
    assert_eq!(again.to_bytes(), p.to_bytes());
    let (i, t) = again.item_by_id("ecu").expect("template");
    assert_eq!((i, t.kind), (1, ItemKind::System));
    let s = t.system.as_ref().expect("block").switches();
    assert_eq!(s.len(), 1);
    assert_eq!((s[0].key.as_str(), s[0].on), ("obd", true));
    assert!(again.item_by_id("nope").is_none());
}

#[test]
fn a_set_property_switched_on_as_a_whole_is_refused() {
    let mut items = valid();
    template(&mut items).properties.push(IntegrationProperty {
        values: vec![PropertyValue {
            key: "lte".into(),
            name: "LTE".into(),
            on: true,
        }],
        on: true,
        ..yes_no("wireless")
    });
    invalid(items, "a set property is switched on as a whole");
}

#[test]
fn an_upper_case_key_is_refused() {
    let mut items = valid();
    template(&mut items).properties.push(yes_no("OBD"));
    invalid(items, "a template key is not a lower-case key");
}

#[test]
fn an_upper_case_value_key_is_refused() {
    let mut items = valid();
    template(&mut items).properties.push(IntegrationProperty {
        values: vec![PropertyValue {
            key: "Lte".into(),
            name: "LTE".into(),
            on: false,
        }],
        ..yes_no("wireless")
    });
    invalid(items, "a template key is not a lower-case key");
}

#[test]
fn a_key_of_25_characters_is_refused_and_24_is_kept() {
    let mut items = valid();
    template(&mut items)
        .properties
        .push(yes_no(&"a".repeat(24)));
    assert!(LibraryPack::new(meta(), items).is_ok());
    let mut items = valid();
    template(&mut items)
        .properties
        .push(yes_no(&"a".repeat(25)));
    invalid(items, "a template key is not a lower-case key");
}

#[test]
fn twenty_five_switches_are_refused_and_twenty_four_are_kept() {
    let set = |n: usize| IntegrationProperty {
        values: (0..n)
            .map(|i| PropertyValue {
                key: format!("v{i}"),
                name: format!("V{i}"),
                on: false,
            })
            .collect(),
        ..yes_no("set")
    };
    // obd + 15 values + 8 values = 24.
    let mut items = valid();
    template(&mut items).properties.push(set(15));
    template(&mut items).properties.push(IntegrationProperty {
        key: "more".into(),
        ..set(8)
    });
    assert!(LibraryPack::new(meta(), items).is_ok());
    let mut items = valid();
    template(&mut items).properties.push(set(15));
    template(&mut items).properties.push(IntegrationProperty {
        key: "more".into(),
        ..set(9)
    });
    assert_eq!(
        refused(items),
        LibraryError::Limit("a template has too many switches")
    );
}

#[test]
fn list_caps_are_refused() {
    let mut items = valid();
    template(&mut items).properties = (0..17).map(|i| yes_no(&format!("p{i}"))).collect();
    assert_eq!(
        refused(items),
        LibraryError::Limit("too many template properties or values")
    );
    let mut items = valid();
    let c = template(&mut items).components[0].clone();
    template(&mut items).components = (0..33)
        .map(|i| TemplateComponent {
            name: format!("C{i}"),
            ..c.clone()
        })
        .collect();
    assert_eq!(
        refused(items),
        LibraryError::Limit("too many template components or interfaces")
    );
    let mut items = valid();
    let a = template(&mut items).assets[0].clone();
    template(&mut items).assets = (0..65)
        .map(|i| TemplateAsset {
            name: format!("A{i}"),
            ..a.clone()
        })
        .collect();
    assert_eq!(
        refused(items),
        LibraryError::Limit("too many template assets or threats")
    );
}

#[test]
fn a_needs_of_nine_keys_is_refused() {
    let mut items = valid();
    items[0].tree.children[0].needs = (0..9).map(|_| "obd".to_owned()).collect();
    assert_eq!(
        refused(items),
        LibraryError::Limit("a node needs too many properties")
    );
    let mut items = valid();
    template(&mut items).components[0].interfaces[0].needs =
        (0..9).map(|_| "obd".to_owned()).collect();
    assert_eq!(
        refused(items),
        LibraryError::Limit("an interface needs too many properties")
    );
}

#[test]
fn a_blank_needs_key_is_refused() {
    let mut items = valid();
    items[0].tree.children[0].needs = vec![" ".into()];
    invalid(items, "a needs key is empty");
}

#[test]
fn a_blank_name_is_refused() {
    let mut items = valid();
    template(&mut items).components[0].interfaces[0].name = "  ".into();
    invalid(items, "a template part has no name");
}

#[test]
fn a_blank_methodology_key_is_refused() {
    let mut items = valid();
    template(&mut items).threats[0].category = String::new();
    invalid(items, "a template methodology key is empty");
}

#[test]
fn a_repeated_name_or_key_is_refused() {
    let mut items = valid();
    template(&mut items).properties.push(yes_no("obd"));
    invalid(items, "a template repeats a name or key");
    let mut items = valid();
    let a = template(&mut items).assets[0].clone();
    template(&mut items).assets.push(a);
    invalid(items, "a template repeats a name or key");
    let mut items = valid();
    let i = template(&mut items).components[0].interfaces[0].clone();
    template(&mut items).components[0].interfaces.push(i);
    invalid(items, "a template repeats a name or key");
}

#[test]
fn an_asset_naming_a_missing_component_is_refused() {
    let mut items = valid();
    template(&mut items).assets[0].component = "Gateway".into();
    invalid(items, "a template refers to a part it does not have");
}

#[test]
fn a_threat_naming_a_missing_asset_is_refused() {
    let mut items = valid();
    template(&mut items).threats[0].asset = "Keys".into();
    invalid(items, "a template refers to a part it does not have");
}

#[test]
fn a_threat_naming_a_fragment_item_is_refused() {
    let mut items = valid();
    items[0].kind = ItemKind::Fragment;
    invalid(items, "a template threat names no tree item");
    let mut items = valid();
    template(&mut items).threats[0].tree = Some("missing".into());
    invalid(items, "a template threat names no tree item");
}

#[test]
fn a_tree_needs_key_the_template_lacks_is_refused() {
    let mut items = valid();
    items[0].tree.children[1].needs = vec!["ota".into()];
    invalid(
        items,
        "a branch needs a property the template does not have",
    );
}

#[test]
fn an_interface_needs_key_the_template_lacks_is_refused() {
    let mut items = valid();
    template(&mut items).components[0].interfaces[0].needs = vec!["ota".into()];
    invalid(
        items,
        "a branch needs a property the template does not have",
    );
}

#[test]
fn a_tree_with_needs_no_template_uses_is_refused() {
    let mut items = valid();
    template(&mut items).threats[0].tree = None;
    invalid(items, "an item needs a property but no template uses it");
}

#[test]
fn a_system_block_on_a_tree_item_is_refused() {
    let mut items = valid();
    items[0].system = items[1].system.clone();
    invalid(items, "only a system item has a system block");
}

#[test]
fn a_system_item_without_a_block_is_refused() {
    let mut items = valid();
    items[1].system = None;
    invalid(items, "a system item has no system block");
}

#[test]
fn a_system_item_whose_tree_has_a_child_is_refused() {
    let mut items = valid();
    items[1].tree = node("ECU", Some(GateKind::Or), vec![node("child", None, vec![])]);
    invalid(items, "a system template's tree is one step");
}

#[test]
fn a_bad_node_key_is_refused() {
    let mut items = valid();
    items[0].tree.key = Some("Root".into());
    invalid(items, "a node key is not valid");
    let mut items = valid();
    items[0].tree.children[1].key = Some("a".repeat(25));
    invalid(items, "a node key is not valid");
}

#[test]
fn a_repeated_node_key_is_refused() {
    let mut items = valid();
    items[0].tree.key = Some("root".into());
    items[0].tree.children[1].key = Some("root".into());
    invalid(items, "two nodes of an item have the same key");
    // The same key in two different items is kept.
    let mut items = valid();
    items[0].tree.key = Some("root".into());
    items[1].tree.key = Some("root".into());
    assert!(LibraryPack::new(meta(), items).is_ok());
}

#[test]
fn a_pack_with_node_keys_round_trips() {
    let mut items = valid();
    items[0].tree.key = Some("take-control".into());
    items[0].tree.children[0].key = Some("via-obd".into());
    let p = LibraryPack::new(meta(), items).expect("valid");
    let bytes = p.to_bytes();
    assert!(String::from_utf8_lossy(&bytes).contains("\"key\":\"via-obd\""));
    let again = LibraryPack::from_bytes(&bytes).expect("reads");
    assert_eq!(again, p);
    assert_eq!(
        again.items()[0].tree.children[0].key.as_deref(),
        Some("via-obd")
    );
    assert_eq!(again.items()[0].tree.children[1].key, None);
}
