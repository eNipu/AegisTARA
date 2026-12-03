use std::sync::Arc;

use aegis_client::commands::Edit;
use aegis_client::explorer::Owner;
use aegis_client::grid::{
    CellEditorKind, CellInput, GridSelection, add_row_edit, cell_editor, delete_rows_edit,
    edit_cell, fill_down, paste_tsv,
};
use aegis_client::i18n::{Catalog, Language};
use aegis_client::pages;
use aegis_client::table::{table_rows, table_rows_for_owner};
use aegis_client::view::{ColumnSpec, Selection, TableId};
use aegis_client::workspace::{Origin, Workspace};
use aegis_model::{AssetId, ElementId, Methodology, ThreatId};

fn run(ws: &mut Workspace, edit: &Edit) {
    let ops = edit.to_ops(ws.project(), "mira", 10).expect("ops");
    ws.apply(ops, Origin::Edit).expect("apply");
}

#[test]
fn misuse_cases_grid_threat_chips_scopes_and_delete_undo() {
    let m = Arc::new(Methodology::iso21434_r155().expect("builtin"));
    let mut ws = Workspace::empty(Arc::clone(&m));
    let (v, c) = (pages::vocabulary(&m), Catalog::load(Language::En));
    let mc = |ws: &Workspace, o| table_rows_for_owner(ws, TableId::MisuseCases, o, &v, &c);
    let (sys, asset) = (ElementId::new_v7(), AssetId::new_v7());
    let (t1, t2) = (ThreatId::new_v7(), ThreatId::new_v7());
    let (m1, m2) = (ElementId::new_v7(), ElementId::new_v7());
    for e in [
        Edit::AddSystem {
            id: sys,
            name: "Body".into(),
        },
        Edit::AddAsset {
            id: asset,
            name: "Fob".into(),
            properties: (0..m.properties().count()).collect(),
        },
        Edit::AddThreat {
            id: t1,
            name: "Spoof".into(),
            asset,
            category: 0,
        },
        Edit::AddThreat {
            id: t2,
            name: "Jam".into(),
            asset,
            category: 0,
        },
        Edit::AddMisuseCase {
            id: m1,
            name: "Relay".into(),
        },
        Edit::SetMisuseCaseDescription {
            id: m1,
            text: "LF".into(),
        },
        Edit::AddMisuseCase {
            id: m2,
            name: "OBD".into(),
        },
        Edit::SetMisuseCaseThreatLink {
            id: m1,
            threat: t1,
            linked: true,
        },
        Edit::SetMisuseCaseThreatLink {
            id: m2,
            threat: t1,
            linked: true,
        },
    ] {
        run(&mut ws, &e);
    }

    let rows = mc(&ws, Owner::Project);
    let (v1, v2) = (
        ws.project().element_visual_id(m1).expect("v1"),
        ws.project().element_visual_id(m2).expect("v2"),
    );
    let texts = |i: usize| {
        rows[i]
            .cells
            .iter()
            .map(|x| x.text.as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].target, Some(Selection::MisuseCase(m1)));
    assert_eq!(rows[1].target, Some(Selection::MisuseCase(m2)));
    assert_eq!(texts(0), vec![v1.as_str(), "Relay", "LF"]);
    assert_eq!(texts(1), vec![v2.as_str(), "OBD", ""]);
    assert!(mc(&ws, Owner::System(sys)).is_empty() && mc(&ws, Owner::Unassigned).is_empty());

    let col = TableId::Threats
        .columns()
        .iter()
        .position(|x| x.key == "misuse-cases")
        .expect("col");
    let tr = table_rows(&ws, TableId::Threats, &v, &c);
    let r1 = tr
        .iter()
        .find(|r| r.target == Some(Selection::Threat(t1)))
        .expect("t1");
    let r2 = tr
        .iter()
        .find(|r| r.target == Some(Selection::Threat(t2)))
        .expect("t2");
    let chips: Vec<_> = r1.cells[col]
        .chips
        .iter()
        .map(|x| (x.target, x.visual_id.as_str(), x.label.as_str()))
        .collect();
    assert_eq!(
        chips,
        vec![
            (Selection::MisuseCase(m1), v1.as_str(), "Relay"),
            (Selection::MisuseCase(m2), v2.as_str(), "OBD")
        ]
    );
    assert!(r2.cells[col].chips.is_empty());

    run(
        &mut ws,
        &delete_rows_edit(&[Selection::MisuseCase(m1)]).expect("del"),
    );
    assert_eq!(mc(&ws, Owner::Project).len(), 1);
    ws.undo().expect("undo");
    assert_eq!(
        table_rows(&ws, TableId::Threats, &v, &c)[0].cells[col]
            .chips
            .len(),
        2
    );

    let cols: Vec<&ColumnSpec> = TableId::MisuseCases.columns().iter().collect();
    let tid = TableId::MisuseCases;
    assert_eq!(
        cell_editor(
            ws.project(),
            tid,
            Some(Selection::MisuseCase(m1)),
            cols[2],
            &v,
            &c
        ),
        CellEditorKind::Text {
            current: "LF".into()
        }
    );
    let blank_edit = edit_cell(
        ws.project(),
        tid,
        Selection::MisuseCase(m1),
        cols[2],
        &CellInput::Text(String::new()),
    )
    .expect("blank");
    run(&mut ws, &blank_edit);
    assert_eq!(mc(&ws, Owner::Project)[0].cells[2].text, "");
    let prev = mc(&ws, Owner::Project);
    let paste = paste_tsv(
        ws.project(),
        tid,
        Owner::Project,
        &prev,
        &cols,
        0,
        1,
        "Relay\tNew\nOBD\t\nClone\tNFC",
        &v,
        &c,
    )
    .expect("paste");
    run(&mut ws, &paste);
    let after = mc(&ws, Owner::Project);
    assert_eq!(
        (
            after.len(),
            after[0].cells[2].text.as_str(),
            after[2].cells[1].text.as_str(),
            after[2].cells[2].text.as_str()
        ),
        (3, "New", "Clone", "NFC")
    );
    let mut sel = GridSelection::single(0, 2);
    sel.extend_to(1, 2);
    let fill_edit = fill_down(ws.project(), tid, &after, &cols, sel).expect("fill");
    run(&mut ws, &fill_edit);
    assert_eq!(mc(&ws, Owner::Project)[1].cells[2].text, "New");
    assert!(add_row_edit(ws.project(), tid, Owner::System(sys), "X").is_err());
}
