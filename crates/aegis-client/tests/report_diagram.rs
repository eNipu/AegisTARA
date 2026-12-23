//! The data-flow diagram in the report (ARC-03).

use std::sync::Arc;

use aegis_canvas::Item;
use aegis_client::report::{Block, Figure, ReportContext, report_doc, report_html, report_pdf};
use aegis_client::workspace::{Origin, Workspace};
use aegis_model::{ComponentId, DataFlowId, Methodology, Op, Provenance, TrustBoundaryId};

fn context() -> ReportContext {
    ReportContext {
        project: "Vehicle".into(),
        user: "Mira".into(),
        now_ms: 1,
        seq: 1,
        unsaved: false,
        community: false,
    }
}

fn diagram(ws: &Workspace) -> Option<Figure> {
    report_doc(ws, &context())
        .blocks
        .into_iter()
        .find_map(|b| match b {
            Block::Figure(f) if f.panels[0].caption.starts_with("Data-flow diagram") => Some(f),
            _ => None,
        })
}

#[test]
fn every_component_and_flow_is_drawn_on_panels_that_fit_the_page() {
    let mut ws = Workspace::empty(Arc::new(Methodology::iso21434_r155().expect("builtin")));
    assert!(diagram(&ws).is_none(), "no component, no diagram");

    let provenance = Provenance::human("mira", 1);
    let ids: Vec<ComponentId> = (0..40).map(|_| ComponentId::new_v7()).collect();
    let mut ops: Vec<Op> = ids
        .iter()
        .enumerate()
        .map(|(i, &id)| Op::AddComponent {
            id,
            name: format!("ECU {i}").into(),
            parent: None,
            provenance: provenance.clone(),
        })
        .collect();
    // A chain through the first thirty; the last ten have no flow.
    ops.extend((0..29).map(|i| Op::AddDataFlow {
        id: DataFlowId::new_v7(),
        name: format!("Frame {i}").into(),
        from: ids[i],
        to: ids[i + 1],
        interface: None,
        provenance: provenance.clone(),
    }));
    ops.push(Op::AddTrustBoundary {
        id: TrustBoundaryId::new_v7(),
        name: "Chassis".into(),
        components: vec![ids[0], ids[35]],
        provenance: provenance.clone(),
    });
    ws.apply(ops, Origin::Edit).expect("item definition");

    let figure = diagram(&ws).expect("diagram");
    assert!(figure.panels.len() > 1);
    let texts: Vec<&str> = figure
        .panels
        .iter()
        .flat_map(|p| &p.list.items)
        .filter_map(|i| match i {
            Item::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    for i in 0..40 {
        let label = format!("C{i:02} ECU {i}");
        assert!(texts.contains(&label.as_str()), "no box for {label}");
    }
    for i in 0..29 {
        let label = format!("DF{i:02}");
        assert!(texts.contains(&label.as_str()), "no line for {label}");
    }
    assert!(texts.contains(&"Chassis"));
    for panel in &figure.panels {
        let (w, h) = panel.size;
        assert!(w <= 520.0 && h <= 540.0, "{w}x{h}");
    }
    assert!(report_html(&ws, &context()).contains("Data-flow diagram (1 of "));
    let pdf = report_pdf(&ws, &context()).expect("pdf");
    assert!(pdf.starts_with(b"%PDF"));
}
