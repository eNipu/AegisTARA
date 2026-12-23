//! Base inheritance rows in configured reports and scoped workbooks.

use std::sync::Arc;

use aegis_client::base::base_marks;
use aegis_client::commands::Edit;
use aegis_client::excel::read_workbook;
use aegis_client::pages::selection_visual_id;
use aegis_client::report::{
    ReportContext, ReportOptions, report_html_with_options, report_workbook_xlsx_in,
};
use aegis_client::systems::view_of_names;
use aegis_client::view::Selection;
use aegis_client::workspace::{Origin, Workspace};
use aegis_model::library::LibraryPack;
use aegis_model::{AssetId, ElementId, Methodology};

fn edit(ws: &mut Workspace, edit: Edit) {
    let ops = edit.to_ops(ws.project(), "mira", 1).unwrap();
    ws.apply(ops, Origin::Edit).unwrap();
}

fn derive(ws: &mut Workspace, name: &str) -> (ElementId, AssetId) {
    let id = ElementId::new_v7();
    let pack = Arc::new(LibraryPack::builtin_demo());
    edit(
        ws,
        Edit::DeriveSystem {
            item: pack.item_by_id("ecu-template").unwrap().0,
            pack,
            id,
            name: name.into(),
            language: aegis_client::i18n::Language::En,
        },
    );
    let firmware = ws
        .project()
        .assets()
        .find(|(_, _, a)| a.name() == "ECU firmware")
        .unwrap()
        .1;
    (id, firmware)
}

fn inheritance_table(html: &str) -> Option<&str> {
    html.split_once("Base inheritance</h2>")?
        .1
        .split_once("</table>")
        .map(|(table, _)| table)
}

#[test]
fn exports_show_exact_live_marks_in_their_scope() {
    let mut ws = Workspace::empty(Arc::new(Methodology::iso21434_r155().unwrap()));
    let (system, firmware) = derive(&mut ws, "Gateway");
    edit(
        &mut ws,
        Edit::RenameAsset {
            asset: firmware,
            name: "Gateway firmware".into(),
        },
    );
    let (_, other) = derive(&mut ws, "Camera");
    edit(
        &mut ws,
        Edit::RenameAsset {
            asset: other,
            name: "Camera firmware".into(),
        },
    );

    let p = ws.project();
    let view = view_of_names(p, &["Gateway".into()]);
    let id_of = |s| selection_visual_id(p, s);
    let control = p
        .assets()
        .find(|(_, _, a)| a.name() == "ECU control functions")
        .unwrap()
        .1;
    let (tree_idx, tree, attack) = p.attack_trees().next().unwrap();
    let step = attack
        .iter()
        .find(|(_, _, n)| n.label() == "Inject frames on the CAN bus")
        .unwrap()
        .1;
    let component = p.components().next().unwrap().1;
    let interface = p
        .interfaces()
        .find(|(_, _, i)| i.name() == "CAN bus")
        .unwrap()
        .1;
    let threat = p.threat_scenarios().next().unwrap().1;
    let tree_id = p.attack_tree_visual_id(tree_idx).unwrap();
    let expected = [
        [
            id_of(Selection::Asset(firmware)),
            "Gateway firmware".into(),
            "Overridden".into(),
        ],
        [
            id_of(Selection::Asset(control)),
            "ECU control functions".into(),
            "Inherited".into(),
        ],
        [
            id_of(Selection::Component(component)),
            "ECU".into(),
            "Inherited".into(),
        ],
        [
            id_of(Selection::Interface(interface)),
            "CAN bus".into(),
            "Inherited".into(),
        ],
        [
            id_of(Selection::Threat(threat)),
            "Take control of the ECU".into(),
            "Inherited".into(),
        ],
        [
            tree_id.clone(),
            "Take control of the ECU".into(),
            "Inherited".into(),
        ],
        [
            format!("{tree_id} / {step}"),
            "Inject frames on the CAN bus".into(),
            "Inherited".into(),
        ],
    ];
    let ctx = ReportContext {
        project: "Vehicle".into(),
        user: "Mira".into(),
        now_ms: 0,
        seq: 0,
        unsaved: false,
        community: false,
    };
    let mut opts = ReportOptions::default();
    opts.profile.filters.systems = vec!["Gateway".into()];
    let html = report_html_with_options(&ws, &ctx, &opts);
    let table = inheritance_table(&html).unwrap();
    for [id, name, status] in &expected {
        assert!(table.contains(&format!(
            "<tr><td>{id}</td><td>{name}</td><td>{status}</td></tr>"
        )));
    }
    assert!(!table.contains("Camera firmware"));

    let workbook = || read_workbook(&report_workbook_xlsx_in(&ws, &[], &view)).unwrap();
    let book = workbook();
    let sheet = book
        .sheets
        .iter()
        .find(|s| s.name == "Base inheritance")
        .unwrap();
    assert_eq!(sheet.headers, ["ID", "Name", "Status"]);
    for row in &expected {
        assert!(
            sheet
                .rows
                .iter()
                .any(|(_, cells)| cells.as_slice() == row.as_slice())
        );
    }
    assert!(
        !sheet
            .rows
            .iter()
            .any(|(_, cells)| cells.iter().any(|v| v == "Camera firmware"))
    );
    assert!(sheet.rows.windows(2).all(|pair| pair[0].1 <= pair[1].1));
    assert_eq!(book, workbook());

    opts.profile.sections.item_definition = false;
    opts.profile.sections.attack_trees = false;
    opts.profile.filters.assets = vec!["ECU control functions".into()];
    let html = report_html_with_options(&ws, &ctx, &opts);
    let table = inheritance_table(&html).unwrap();
    assert!(table.contains("<td>ECU control functions</td><td>Inherited</td>"));
    for index in [0, 2, 3, 4, 5, 6] {
        assert!(!table.contains(&format!("<td>{}</td>", expected[index][0])));
    }
    opts.profile.sections.assets = false;
    opts.profile.sections.threats = false;
    assert!(inheritance_table(&report_html_with_options(&ws, &ctx, &opts)).is_none());
    opts.profile.sections = Default::default();
    opts.profile.filters.assets.clear();

    edit(&mut ws, Edit::RemoveTree { tree });
    assert!(!base_marks(ws.project()).contains_key(&Selection::Tree(tree)));
    edit(&mut ws, Edit::DetachBase { system });
    assert!(inheritance_table(&report_html_with_options(&ws, &ctx, &opts)).is_none());
    let book = read_workbook(&report_workbook_xlsx_in(&ws, &[], &view)).unwrap();
    assert!(!book.sheets.iter().any(|s| s.name == "Base inheritance"));
}
