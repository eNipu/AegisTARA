//! The built-in Mermaid-style sketch parser, layout and SVG output (252-sketch).

use aegis_canvas::Item;
use aegis_client::diagram::{self, Direction, EdgeStyle, parse_mermaid, to_display_list, to_svg};

#[test]
fn parses_nodes_edges_labels_and_styles() {
    let src = "graph TD\n    A[ECU] -->|CAN-FD| B[Gateway]\n    B -.-> C[Cloud]\n    C ==> D[OTA]\n    A --> B --> C\n";
    let d = parse_mermaid(src).expect("parse");
    assert_eq!(d.direction, Direction::Td);
    assert_eq!(d.nodes.len(), 4);
    assert_eq!(d.nodes[0].label, "ECU");
    assert_eq!(d.nodes[3].id, "D");
    assert_eq!(d.edges.len(), 5);
    assert_eq!(d.edges[0].label.as_deref(), Some("CAN-FD"));
    assert_eq!(d.edges[0].style, EdgeStyle::Solid);
    assert_eq!(d.edges[1].style, EdgeStyle::Dotted);
    assert_eq!(d.edges[2].style, EdgeStyle::Thick);
    // Chain A --> B --> C adds edges (A,B) and (B,C).
    assert!(
        d.edges
            .iter()
            .any(|e| d.nodes[e.from].id == "A" && d.nodes[e.to].id == "B")
    );
    assert!(
        d.edges
            .iter()
            .any(|e| d.nodes[e.from].id == "B" && d.nodes[e.to].id == "C")
    );
}

#[test]
fn supports_all_directions_and_shape_syntaxes() {
    for (header, dir) in [
        ("graph TD", Direction::Td),
        ("flowchart LR", Direction::Lr),
        ("graph BT", Direction::Bt),
        ("flowchart RL", Direction::Rl),
    ] {
        let d = parse_mermaid(&format!("{header}\n  x(y) --> z>r]\n")).expect("parse");
        assert_eq!(d.direction, dir);
        assert_eq!(d.nodes[0].label, "y");
        assert_eq!(d.nodes[1].label, "r");
    }
}

#[test]
fn subgraphs_become_clusters_and_comments_are_ignored() {
    let src = "%% a comment\ngraph LR\n  subgraph inside [Inner]\n    A --> B\n  end\n  B --> C\n  classDef x fill:red\n";
    let d = parse_mermaid(src).expect("parse");
    assert_eq!(d.clusters.len(), 1);
    assert_eq!(d.clusters[0].title, "Inner");
    assert_eq!(d.clusters[0].members.len(), 2);
    assert_eq!(d.nodes.len(), 3);
}

#[test]
fn malformed_input_reports_the_line() {
    assert!(parse_mermaid("graph TD\n  A -->\n").is_err());
    assert!(parse_mermaid("graph XX\n  A --> B\n").is_err());
    assert!(parse_mermaid("graph TD\n  end\n").is_err());
}

#[test]
fn layout_separates_layers_and_handles_cycles() {
    let src = "graph TD\n  A --> B\n  B --> C\n  C --> B\n  D --> A\n";
    let d = parse_mermaid(src).expect("parse");
    let (list, size) = to_display_list(&d);
    assert!(size.w > 0.0 && size.h > 0.0);
    // Every node becomes a rect with a text label.
    let rects = list
        .items
        .iter()
        .filter(|i| matches!(i, Item::Rect { node: Some(_), .. }))
        .count();
    assert_eq!(rects, 4);
    let texts = list
        .items
        .iter()
        .filter(|i| matches!(i, Item::Text { .. }))
        .count();
    assert_eq!(texts, 4);
    // Edges produce curves plus arrowhead polylines.
    let curves = list
        .items
        .iter()
        .filter(|i| matches!(i, Item::Curve { .. }))
        .count();
    assert_eq!(curves, 4);
}

#[test]
fn svg_output_contains_labels_and_is_standalone() {
    let d = parse_mermaid("graph TD\n  A[ECU] -->|bus| B[Gateway]\n").expect("parse");
    let svg = to_svg(&d);
    assert!(svg.contains("<svg"), "svg root: {svg}");
    assert!(svg.contains("ECU"));
    assert!(svg.contains("Gateway"));
    assert!(svg.contains("bus"));
}

#[test]
fn item_diagram_source_roundtrips_through_the_document_row() {
    use aegis_client::commands::Edit;
    use aegis_client::i18n::{Catalog, Language};
    use aegis_client::workspace::{Origin, Workspace};
    use aegis_model::Methodology;
    use std::sync::Arc;

    let words = Catalog::load(Language::En);
    let m = Arc::new(Methodology::iso21434_r155().expect("builtin"));
    let mut ws = Workspace::empty(Arc::clone(&m));
    assert_eq!(diagram::item_diagram_source(ws.project()), "");

    for edit in diagram::set_item_diagram_edits(ws.project(), "graph TD\n  A --> B\n", &words) {
        let ops = edit.to_ops(ws.project(), "tester", 1).expect("ops");
        ws.apply(ops, Origin::Edit).expect("apply");
    }
    assert_eq!(
        diagram::item_diagram_source(ws.project()),
        "graph TD\n  A --> B"
    );

    // A second edit reuses the same row instead of adding another.
    let edits = diagram::set_item_diagram_edits(ws.project(), "graph LR\n  X --> Y\n", &words);
    assert_eq!(edits.len(), 1, "existing row is updated in place");
    assert!(matches!(edits[0], Edit::SetDescription { .. }));
    for edit in edits {
        let ops = edit.to_ops(ws.project(), "tester", 2).expect("ops");
        ws.apply(ops, Origin::Edit).expect("apply again");
    }
    assert_eq!(
        diagram::item_diagram_source(ws.project()),
        "graph LR\n  X --> Y"
    );
    let docs = ws
        .project()
        .elements(aegis_model::ElementKind::Document)
        .filter(|(_, e)| {
            matches!(
                e.attribute("document-id"),
                Some(aegis_model::AttrValue::Text(t)) if t.as_ref() == diagram::ITEM_DIAGRAM_DOC_ID
            )
        })
        .count();
    assert_eq!(docs, 1, "exactly one backing document row");
}
