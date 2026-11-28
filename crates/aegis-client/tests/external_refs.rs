//! References to items in other tools (TRC-01).

use std::sync::Arc;

use aegis_client::commands::Edit;
use aegis_client::excel::read_workbook;
use aegis_client::report::{Block, ReportContext, report_doc, report_workbook_xlsx};
use aegis_client::workspace::{Origin, Workspace};
use aegis_model::{
    AssetId, ElementRef, ExternalRef, ExternalSystem, MAX_EXTERNAL_REFS, Methodology, ModelError,
    Op, OpCodec, Project, Provenance,
};

fn jira(key: &str, url: &str) -> ExternalRef {
    ExternalRef {
        system: ExternalSystem::Jira,
        key: key.into(),
        title: "Sign updates".into(),
        url: url.into(),
        synced_ms: Some(7),
    }
}

fn methodology() -> Arc<Methodology> {
    Arc::new(Methodology::iso21434_r155().expect("builtin"))
}

fn run(ws: &mut Workspace, edit: &Edit) {
    let ops = edit.to_ops(ws.project(), "mira", 1).expect("builds");
    ws.apply(ops, Origin::Edit).expect("applies");
}

fn project_with_a_reference() -> (Workspace, AssetId, ElementRef) {
    let mut ws = Workspace::empty(methodology());
    let asset = AssetId::new_v7();
    run(
        &mut ws,
        &Edit::AddAsset {
            id: asset,
            name: "Firmware".into(),
            properties: vec![0],
        },
    );
    let target = ElementRef::Asset(asset);
    run(
        &mut ws,
        &Edit::SetExternalRefs {
            target,
            refs: vec![jira("  SEC-42 ", "https://tracker.example/SEC-42")],
        },
    );
    (ws, asset, target)
}

#[test]
fn references_are_saved_loaded_reported_and_undone() {
    let (mut ws, _, target) = project_with_a_reference();
    let expected = [jira("SEC-42", "https://tracker.example/SEC-42")];
    assert_eq!(ws.project().external_refs(target), expected);

    let mut bytes = Vec::new();
    ws.project().save(&mut bytes).expect("saves");
    let loaded = Project::load(bytes.as_slice(), methodology()).expect("loads");
    assert_eq!(&loaded, ws.project());
    let mut again = Vec::new();
    loaded.save(&mut again).expect("saves");
    assert_eq!(again, bytes, "same bytes again");

    let files = ws.project().to_workspace_files().expect("files");
    assert!(files.iter().any(|f| f.path == "external-refs.json"));
    let from_files = Project::from_workspace_files(
        files.iter().map(|f| (f.path.as_str(), f.bytes.as_slice())),
        methodology(),
    )
    .expect("loads files");
    assert_eq!(&from_files, ws.project());

    let op = Op::SetExternalRefs {
        target,
        refs: expected.to_vec().into(),
        provenance: Provenance::human("mira", 2),
    };
    let codec = OpCodec::new(methodology());
    let record = codec.encode(&op).expect("encodes");
    assert_eq!(codec.decode(&record).expect("decodes"), op);

    let context = ReportContext {
        project: "Vehicle".into(),
        user: "Mira".into(),
        now_ms: 1,
        seq: 1,
        unsaved: false,
    };
    let doc = report_doc(&ws, &context);
    assert!(doc.blocks.iter().any(|b| matches!(
        b,
        Block::Table { rows, .. } if rows.iter().any(|r| r.contains(&"SEC-42".to_owned()))
    )));
    let book = read_workbook(&report_workbook_xlsx(&ws)).expect("reads");
    assert!(book.sheets.iter().any(|s| s.name == "External references"));

    ws.undo().expect("undo");
    assert!(ws.project().external_refs(target).is_empty());
    assert!(
        !ws.project()
            .to_workspace_files()
            .expect("files")
            .iter()
            .any(|f| f.path == "external-refs.json"),
        "a project without references is saved as before"
    );
}

#[test]
fn removing_the_element_clears_its_references_and_one_undo_restores_both() {
    let (mut ws, asset, target) = project_with_a_reference();
    let before = ws.project().clone();
    let refused = ws.apply(vec![Op::RemoveAsset { id: asset }], Origin::Edit);
    assert!(
        refused.is_err(),
        "the model keeps references with their element"
    );

    run(&mut ws, &Edit::RemoveAsset { asset });
    assert!(ws.project().external_refs(target).is_empty());
    ws.undo().expect("undo");
    assert_eq!(ws.project(), &before);
}

#[test]
fn bad_references_are_refused() {
    let (ws, _, target) = project_with_a_reference();
    let apply = |refs: Vec<ExternalRef>| {
        ws.project().clone().apply(Op::SetExternalRefs {
            target,
            refs: refs.into(),
            provenance: Provenance::default(),
        })
    };
    for url in [
        "javascript:alert(1)",
        "file:///etc/passwd",
        "https://",
        "https://a b",
        "HTTPS://upper.example",
    ] {
        assert!(
            matches!(
                apply(vec![jira("A-1", url)]),
                Err(ModelError::InvalidExternalRef { position: 0 })
            ),
            "{url}"
        );
    }
    assert!(apply(vec![jira("", "")]).is_err(), "empty key");
    assert!(apply(vec![jira("A-1", ""), jira("A-1", "")]).is_err());
    let many = (0..=MAX_EXTERNAL_REFS)
        .map(|i| jira(&format!("A-{i}"), ""))
        .collect();
    assert!(matches!(
        apply(many),
        Err(ModelError::TooManyExternalRefs { .. })
    ));
    assert!(apply(vec![jira("A-1", "")]).is_ok());
}
