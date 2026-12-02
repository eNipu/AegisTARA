//! The rules of the Figures tab (job 230, slice 230a).

use std::sync::Arc;

use aegis_client::commands::Edit;
use aegis_client::figures::{
    FigureFileError, MAX_FIGURE_FILE_BYTES, caption_from_file_name, check_figure, element_choice,
    figure_rows, figure_target, read_figure, target_label,
};
use aegis_client::i18n::{Catalog, Language};
use aegis_client::report::FigureAttachment;
use aegis_client::view::{Selection, element_ref_to_target};
use aegis_client::workspace::{Origin, Workspace};
use aegis_model::{
    AssetId, AssumptionId, ClaimId, ComponentId, ConditionId, ControlId, DamageId, DataFlowId,
    ElementRef, GoalId, InterfaceId, Methodology, NodeId, PartyId, SharedStepId, ThreatId, TreeId,
    TrustBoundaryId,
};
use aegis_server::store::{MAX_FIGURE_BYTES, validate_and_sanitize_figure, validate_target};

const SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10"/></svg>"#;

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    out.extend_from_slice(&13u32.to_be_bytes());
    out.extend_from_slice(b"IHDR");
    out.extend_from_slice(&width.to_be_bytes());
    out.extend_from_slice(&height.to_be_bytes());
    out.extend_from_slice(&[8, 6, 0, 0, 0]);
    out.extend_from_slice(&0u32.to_be_bytes()); // CRC
    out.extend_from_slice(b"\x00\x00\x00\x00IEND\xae\x42\x60\x82");
    out
}

fn jpeg(width: u16, height: u16) -> Vec<u8> {
    let mut out = vec![0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x11, 0x08];
    out.extend_from_slice(&height.to_be_bytes());
    out.extend_from_slice(&width.to_be_bytes());
    out.extend_from_slice(&[3, 1, 0x11, 0, 2, 0x11, 1, 3, 0x11, 1]);
    out.extend_from_slice(&[0xFF, 0xD9]);
    out
}

fn long_svg() -> Vec<u8> {
    let mut out = b"<!-- ".to_vec();
    out.extend(std::iter::repeat_n(b'x', 2000));
    out.extend_from_slice(b" -->");
    out.extend_from_slice(SVG);
    out
}

/// A workspace with one asset, `A00`.
fn workspace() -> (Workspace, AssetId) {
    let mut ws = Workspace::empty(Arc::new(Methodology::iso21434_r155().expect("builtin")));
    let id = AssetId::new_v7();
    let ops = Edit::AddAsset {
        id,
        name: "ECU".into(),
        properties: vec![0],
    }
    .to_ops(ws.project(), "tester", 1)
    .expect("ops");
    ws.apply(ops, Origin::Edit).expect("applies");
    (ws, id)
}

#[test]
fn check_figure_agrees_with_the_server() {
    for (bytes, media) in [
        (png(640, 480), "image/png"),
        (jpeg(64, 48), "image/jpeg"),
        (SVG.to_vec(), "image/svg+xml"),
        (long_svg(), "image/svg+xml"),
    ] {
        assert_eq!(check_figure(&bytes), Ok(media));
        assert!(
            validate_and_sanitize_figure(media, &bytes, MAX_FIGURE_BYTES).is_ok(),
            "the server refuses a {media} the client accepts"
        );
    }
    assert_eq!(check_figure(b"hello"), Err(FigureFileError::NotAnImage));
    assert!(validate_and_sanitize_figure("image/svg+xml", b"hello", MAX_FIGURE_BYTES).is_err());
    assert_eq!(check_figure(b""), Err(FigureFileError::Empty));
    let mut big = png(1, 1);
    big.resize(MAX_FIGURE_FILE_BYTES + 1, 0);
    assert_eq!(check_figure(&big), Err(FigureFileError::TooLarge));
    big.truncate(MAX_FIGURE_FILE_BYTES);
    assert_eq!(check_figure(&big), Ok("image/png"));
    assert_eq!(MAX_FIGURE_FILE_BYTES, MAX_FIGURE_BYTES);
}

#[test]
fn read_figure_checks_the_file_and_stops_at_the_cap() {
    let dir = std::env::temp_dir();
    let pid = std::process::id();
    let good = dir.join(format!("aegis-figures-{pid}-good.png"));
    let big = dir.join(format!("aegis-figures-{pid}-big.png"));
    let missing = dir.join(format!("aegis-figures-{pid}-missing.png"));
    std::fs::write(&good, png(640, 480)).expect("write");
    let mut large = png(1, 1);
    large.resize(MAX_FIGURE_FILE_BYTES + 1, 0);
    std::fs::write(&big, &large).expect("write");

    assert_eq!(read_figure(&good), Ok(png(640, 480)));
    assert_eq!(read_figure(&big), Err(FigureFileError::TooLarge));
    assert!(matches!(
        read_figure(&missing),
        Err(FigureFileError::Unreadable(_))
    ));

    std::fs::remove_file(&good).expect("remove");
    std::fs::remove_file(&big).expect("remove");
}

#[test]
fn figure_target_covers_every_selection() {
    let mapped = [
        Selection::Component(ComponentId::new_v7()),
        Selection::Interface(InterfaceId::new_v7()),
        Selection::DataFlow(DataFlowId::new_v7()),
        Selection::TrustBoundary(TrustBoundaryId::new_v7()),
        Selection::Asset(AssetId::new_v7()),
        Selection::Threat(ThreatId::new_v7()),
        Selection::Tree(TreeId::new_v7()),
    ];
    for sel in mapped {
        let r = figure_target(sel).unwrap_or_else(|| panic!("{sel:?} not mapped"));
        assert!(
            validate_target(&element_ref_to_target(r)).is_ok(),
            "the server refuses the target of {sel:?}"
        );
    }
    let tree = TreeId::new_v7();
    let node = Selection::TreeNode(tree, NodeId::new_v7());
    assert_eq!(figure_target(node), Some(ElementRef::Tree(tree)));
    assert!(validate_target(&element_ref_to_target(ElementRef::Tree(tree))).is_ok());

    let refused = [
        Selection::Damage(DamageId::new_v7()),
        Selection::SharedStep(SharedStepId::new_v7()),
        Selection::Control(ControlId::new_v7()),
        Selection::Goal(GoalId::new_v7()),
        Selection::Claim(ClaimId::new_v7()),
        Selection::Party(PartyId::new_v7()),
        Selection::Condition(ConditionId::new_v7()),
        Selection::Assumption(AssumptionId::new_v7()),
    ];
    for sel in refused {
        assert_eq!(figure_target(sel), None, "{sel:?} mapped");
    }
}

#[test]
fn target_labels_and_element_choice() {
    let (ws, id) = workspace();
    let en = Catalog::load(Language::En);
    let names = ws.project().methodology().element_names().clone();
    let label = |t: &str| target_label(t, ws.project(), &names, &en);

    assert_eq!(label(""), "Project");
    assert_eq!(label("project"), "Project");
    assert_eq!(label("item_description"), en.tr("item-description"));
    assert_eq!(label(&format!("asset:{id}")), "Asset A00");
    assert_eq!(
        label(&format!("asset:{}", AssetId::new_v7())),
        "Removed element"
    );
    assert_eq!(label("garbage"), "garbage");

    assert_eq!(
        element_choice(Some(Selection::Asset(id)), ws.project(), &names, &en),
        Some((format!("asset:{id}"), "Asset A00".to_owned()))
    );
    assert_eq!(
        element_choice(
            Some(Selection::Damage(DamageId::new_v7())),
            ws.project(),
            &names,
            &en
        ),
        None
    );
    assert_eq!(element_choice(None, ws.project(), &names, &en), None);
}

#[test]
fn figure_rows_show_target_format_and_size() {
    let (ws, id) = workspace();
    let en = Catalog::load(Language::En);
    let names = ws.project().methodology().element_names().clone();
    let figures = [
        FigureAttachment {
            target: String::new(),
            media_type: "image/png".into(),
            width_px: 640,
            height_px: 480,
            size_bytes: 999,
            caption: "Gateway".into(),
            figure_id: "f1".into(),
            data: vec![1, 2, 3],
            ..Default::default()
        },
        FigureAttachment {
            target: format!("asset:{id}"),
            media_type: "image/svg+xml".into(),
            width_px: 10,
            height_px: 10,
            size_bytes: 2048,
            figure_id: "f2".into(),
            ..Default::default()
        },
        FigureAttachment {
            media_type: "image/jpeg".into(),
            size_bytes: 5 * 1024 * 1024,
            figure_id: "f3".into(),
            ..Default::default()
        },
    ];
    let rows = figure_rows(&figures, ws.project(), &names, &en);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].figure_id, "f1");
    assert_eq!(rows[0].caption, "Gateway");
    assert_eq!(rows[0].target, "project");
    assert_eq!(rows[1].target, format!("asset:{id}"));
    assert_eq!(rows[0].target_label, "Project");
    assert_eq!(rows[1].target_label, "Asset A00");
    assert_eq!(rows[0].format, "PNG");
    assert_eq!(rows[1].format, "SVG");
    assert_eq!(rows[2].format, "JPEG");
    assert_eq!(rows[0].dimensions, "640 × 480");
    assert_eq!(rows[0].size, "999 B");
    assert_eq!(rows[1].size, "2 KB");
    assert_eq!(rows[2].size, "5.0 MB");
}

#[test]
fn caption_comes_from_the_file_name() {
    assert_eq!(
        caption_from_file_name("System diagram.png"),
        "System diagram"
    );
    assert_eq!(caption_from_file_name("a.b.svg"), "a.b");
}

const EN: &str = include_str!("../locales/en/main.ftl");

#[test]
fn every_job_230_id_resolves_in_every_language() {
    let mut lines = EN.lines();
    assert!(
        lines.any(|l| l == "# Figures (job 230)"),
        "the job-230 block heading is missing"
    );
    let mut ids: Vec<&str> = lines
        .take_while(|l| !l.starts_with('#'))
        .filter_map(|l| l.split_once(" =").map(|(id, _)| id))
        .collect();
    assert_eq!(ids.len(), 18, "ids collected: {ids:?}");
    assert!(ids.iter().all(|id| id.starts_with("figures-")));
    ids.extend(["cmd-show-figures", "cmd-show-figures-tip"]);
    for language in [Language::En, Language::Ja, Language::Pseudo] {
        let catalog = Catalog::load(language);
        for id in &ids {
            assert!(
                !catalog.tr(id).starts_with('['),
                "{id} missing in {language:?}"
            );
        }
    }
    let en = Catalog::load(Language::En);
    assert_eq!(
        FigureFileError::NotAnImage.message("notes.txt", &en),
        "notes.txt is not a PNG, JPEG or SVG picture."
    );
}
