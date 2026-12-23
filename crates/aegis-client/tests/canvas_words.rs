//! What a screen reader says about a node of the attack tree, in the
//! language of the window (job 051, gap G14).

use aegis_canvas::NodeKind;
use aegis_canvas::access::NodeAccess;
use aegis_client::canvas_words::{CanvasWords, node_sentence};
use aegis_client::i18n::{Catalog, Language};
use aegis_model::GateKind;

/// A step in the middle of a tree, with everything a step can say.
fn step() -> NodeAccess {
    NodeAccess {
        node: 4,
        label: "Relay to vehicle <antenna> & start".into(),
        kind: NodeKind::Step,
        depth: 2,
        parent: Some(1),
        parent_label: Some("Keyless entry relay attack".into()),
        position: 2,
        siblings: 2,
        children: 0,
        score: Some("14 · Medium".into()),
        critical: true,
        shared_from: 0,
        via: None,
        capped: None,
        excluded: None,
    }
}

/// The root of a tree with `children` children.
fn root(children: u32) -> NodeAccess {
    NodeAccess {
        node: 0,
        label: "Steal vehicle".into(),
        kind: NodeKind::Gate(GateKind::Or),
        depth: 0,
        parent: None,
        parent_label: None,
        position: 1,
        siblings: 1,
        children,
        score: None,
        critical: false,
        ..step()
    }
}

#[test]
fn an_english_window_says_what_a_node_is_and_where_it_sits() {
    let en = Catalog::load(Language::En);
    assert_eq!(
        node_sentence(&root(2), false, &en),
        "Steal vehicle. OR gate with 2 children. Root of the tree."
    );
    assert_eq!(
        node_sentence(&root(1), true, &en),
        "Steal vehicle. OR gate with 1 child. Root of the tree. Selected."
    );
    assert_eq!(
        node_sentence(&step(), false, &en),
        "Relay to vehicle <antenna> & start. Step. Child 2 of 2 under Keyless entry relay attack. \
         Rating 14 · Medium. On the deciding path."
    );
    let shared = NodeAccess {
        kind: NodeKind::Gate(GateKind::SeqAnd),
        children: 3,
        shared_from: 1,
        score: None,
        critical: false,
        via: Some("ADAS ECU / JTAG".into()),
        capped: Some("JTAG disabled on ADAS ECU".into()),
        excluded: Some("Every attack path is excluded.".into()),
        ..step()
    };
    assert_eq!(
        node_sentence(&shared, false, &en),
        "Relay to vehicle <antenna> & start. Sequential AND gate with 3 children. \
         Child 2 of 2 under Keyless entry relay attack. Goes through ADAS ECU / JTAG. \
         Capped by JTAG disabled on ADAS ECU. Excluded: Every attack path is excluded. \
         Also reached from 1 other gate."
    );
}

#[test]
fn a_japanese_window_says_it_in_japanese() {
    let ja = Catalog::load(Language::Ja);
    let everything = NodeAccess {
        label: "鍵".into(),
        parent_label: Some("親".into()),
        shared_from: 2,
        via: Some("経路".into()),
        capped: Some("管理策".into()),
        excluded: Some("理由。".into()),
        ..step()
    };
    for (node, selected) in [(everything, true), (root(0), false), (root(1), true)] {
        let text = node_sentence(&node, selected, &ja);
        for word in [
            "Step", "gate", "Child", "Root", "Rating", "Goes", "Capped", "Excluded", "path",
            "reached", "Selected",
        ] {
            assert!(!text.contains(word), "{word} is English in: {text}");
        }
        assert!(!text.contains('['), "a message is missing in: {text}");
        assert!(!text.contains("。。"), "two full stops in: {text}");
    }
}

#[test]
fn the_words_drawn_on_the_canvas_follow_the_language() {
    let en = CanvasWords::new(&Catalog::load(Language::En));
    assert_eq!(en.node_words(), aegis_canvas::NodeWords::default());
    let ja = CanvasWords::new(&Catalog::load(Language::Ja));
    let ja = ja.node_words();
    for word in [ja.step, ja.ghost, ja.excluded] {
        assert!(!word.is_ascii(), "{word} is still English");
    }
}
