//! The words on the canvas and of its screen reader names, in the language of
//! the window. `aegis_canvas` itself knows no UI language.

use aegis_canvas::NodeWords;
use aegis_canvas::access::NodeAccess;
use aegis_canvas::scene::NodeKind;
use aegis_model::GateKind;

use crate::i18n::Catalog;

/// The words the canvas draws on a node, looked up once per drawing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CanvasWords {
    step: String,
    ghost: String,
    excluded: String,
}

impl CanvasWords {
    /// The words in the language of `words`.
    #[must_use]
    pub fn new(words: &Catalog) -> Self {
        Self {
            step: words.tr("canvas-step"),
            ghost: words.tr("canvas-ghost"),
            excluded: words.tr("excluded-mark"),
        }
    }

    /// The words as the renderer takes them.
    #[must_use]
    pub fn node_words(&self) -> NodeWords<'_> {
        NodeWords {
            step: &self.step,
            ghost: &self.ghost,
            excluded: &self.excluded,
        }
    }
}

/// What a screen reader says about one node, in plain words. `selected` adds
/// that the node is selected.
#[must_use]
pub fn node_sentence(a: &NodeAccess, selected: bool, words: &Catalog) -> String {
    let mut out = words.tr_with("access-node", &[("name", bare(&a.label))]);
    let mut say = |id: &str, args: &[(&str, &str)]| out.push_str(&words.tr_with(id, args));
    match a.kind {
        NodeKind::Step => say("access-step", &[]),
        NodeKind::Gate(gate) => {
            let gate = words.tr(match gate {
                GateKind::Or => "tree-kind-or",
                GateKind::And => "tree-kind-and",
                GateKind::SeqAnd => "tree-kind-seq",
            });
            let n = a.children.to_string();
            let children = match a.children {
                0 => words.tr("access-children-none"),
                1 => words.tr("access-children-one"),
                _ => words.tr_with("access-children", &[("n", &n)]),
            };
            say(
                "access-gate",
                &[("gate", &gate), ("children", &children), ("n", &n)],
            );
        }
    }
    match &a.parent_label {
        Some(parent) => say(
            "access-child-of",
            &[
                ("at", &a.position.to_string()),
                ("count", &a.siblings.to_string()),
                ("parent", bare(parent)),
            ],
        ),
        None => say("access-root", &[]),
    }
    for (id, name, value) in [
        ("access-rating", "score", &a.score),
        ("access-via", "item", &a.via),
        ("access-capped", "control", &a.capped),
        ("access-excluded", "reason", &a.excluded),
    ] {
        if let Some(value) = value {
            say(id, &[(name, bare(value))]);
        }
    }
    if a.critical {
        say("access-deciding", &[]);
    }
    match a.shared_from {
        0 => {}
        1 => say("access-shared-one", &[]),
        n => say("access-shared", &[("n", &n.to_string())]),
    }
    if selected {
        say("access-selected", &[]);
    }
    out
}

/// `text` without its full stop, because the sentence adds one.
fn bare(text: &str) -> &str {
    text.trim_end_matches(['.', '。'])
}
