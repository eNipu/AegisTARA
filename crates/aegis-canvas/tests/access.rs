//! What a screen reader is told about the nodes of an attack tree (job 051,
//! gap G14). The sample tree: node 0 "Steal vehicle" (OR) has the gates
//! 1 "Keyless entry relay attack" (sequential AND) and 2 "Reprogram key via
//! OBD-II port" (AND); 1 owns the steps 3 and 4 and also reaches the shared
//! step 5, which 2 owns together with the steps 6 and 7.

mod common;

use aegis_canvas::access::describe;
use aegis_canvas::{LayoutConfig, NodeKind, NodeStyle, Scene, Tone};

fn scene() -> Scene {
    let tree = common::sample();
    Scene::from_tree(&tree, LayoutConfig::default(), |i| NodeStyle {
        score: (i.index() >= 3).then(|| format!("{} · Medium", 10 + i.index())),
        tone: Tone::Medium,
        critical: i.index() == 4,
        ghost: false,
        via: None,
        capped: None,
        excluded: None,
        excluded_label: None,
    })
}

#[test]
fn the_root_is_a_gate_with_children_and_no_parent() {
    let s = scene();
    let a = describe(&s, 0).expect("root");
    assert_eq!(a.label, "Steal vehicle");
    assert!(matches!(a.kind, NodeKind::Gate(_)));
    assert_eq!((a.depth, a.children, a.parent), (0, 2, None));
}

#[test]
fn a_step_says_where_it_sits_and_how_it_is_rated() {
    let s = scene();
    let a = describe(&s, 4).expect("relay step");
    assert_eq!((a.depth, a.position, a.siblings), (2, 2, 2));
    assert_eq!(
        a.parent_label.as_deref(),
        Some("Keyless entry relay attack")
    );
}

#[test]
fn a_gate_in_the_middle_counts_the_shared_child_too() {
    let s = scene();
    let a = describe(&s, 1).expect("keyless");
    assert_eq!(a.children, 3, "two own steps and the shared one");
}

#[test]
fn a_shared_step_says_it_is_reached_from_another_gate() {
    let s = scene();
    let a = describe(&s, 5).expect("shared");
    assert_eq!(a.shared_from, 1);
    assert_eq!((a.position, a.siblings), (1, 3));
    assert_eq!(
        a.parent_label.as_deref(),
        Some("Reprogram key via OBD-II port")
    );
}

#[test]
fn a_node_that_does_not_exist_has_no_description() {
    let s = scene();
    assert!(describe(&s, 99).is_none());
}

#[test]
fn an_excluded_node_carries_its_reasons_in_its_description() {
    let tree = common::sample();
    let s = Scene::from_tree(&tree, LayoutConfig::default(), |i| NodeStyle {
        excluded: (i.index() == 3).then(|| "Needs CF00 Ethernet (off)".into()),
        ..NodeStyle::default()
    });

    let excluded = describe(&s, 3).expect("excluded step");
    assert_eq!(
        excluded.excluded.as_deref(),
        Some("Needs CF00 Ethernet (off)")
    );

    let included = describe(&s, 4).expect("included step");
    assert_eq!(included.excluded, None);
}

#[test]
fn a_control_off_node_carries_control_off_in_its_description() {
    let tree = common::sample();
    let s = Scene::from_tree(&tree, LayoutConfig::default(), |i| match i.index() {
        3 => NodeStyle {
            excluded: Some("control off".into()),
            excluded_label: Some("control off".into()),
            ..NodeStyle::default()
        },
        4 => NodeStyle {
            excluded: Some("Needs CF00 Ethernet (off)".into()),
            excluded_label: Some("control off".into()),
            ..NodeStyle::default()
        },
        _ => NodeStyle::default(),
    });

    let off = describe(&s, 3).expect("control off step");
    assert_eq!(off.excluded.as_deref(), Some("control off"));

    let both = describe(&s, 4).expect("both reasons step");
    assert_eq!(
        both.excluded.as_deref(),
        Some("control off: Needs CF00 Ethernet (off)")
    );
}
