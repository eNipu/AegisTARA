//! The Excel import screen state: field mapping, sheet and column choice,
//! live preview, file size cap and translated labels (job 231, slice 231a).

use std::collections::HashSet;
use std::sync::Arc;

use aegis_client::excel::{ExcelError, ExcelMapping, MAX_XLSX_BYTES};
use aegis_client::excel_import::{ExcelField, ImportScreen, read_file};
use aegis_client::i18n::{Catalog, Language};
use aegis_client::report::report_workbook_xlsx;
use aegis_client::sample::sample_ops;
use aegis_client::workspace::{Origin, Workspace};
use aegis_model::Methodology;

struct Fixture {
    m: Arc<Methodology>,
    bytes: Vec<u8>,
    empty: Workspace,
}

fn fixture() -> Fixture {
    let m = Arc::new(Methodology::iso21434_r155().expect("builtin"));
    let mut sample = Workspace::empty(Arc::clone(&m));
    sample
        .apply(sample_ops(&m, "mira", 1).expect("sample"), Origin::Edit)
        .expect("sample applies");
    let bytes = report_workbook_xlsx(&sample);
    let empty = Workspace::empty(Arc::clone(&m));
    Fixture { m, bytes, empty }
}

#[test]
fn every_field_maps_to_its_own_column() {
    let d = ExcelMapping::default;
    let cases: [(ExcelField, ExcelMapping); 16] = [
        (
            ExcelField::Component,
            ExcelMapping {
                component_col: Some(7),
                ..d()
            },
        ),
        (
            ExcelField::System,
            ExcelMapping {
                system_col: Some(7),
                ..d()
            },
        ),
        (
            ExcelField::Asset,
            ExcelMapping {
                asset_col: Some(7),
                ..d()
            },
        ),
        (
            ExcelField::Properties,
            ExcelMapping {
                properties_col: Some(7),
                ..d()
            },
        ),
        (
            ExcelField::Damage,
            ExcelMapping {
                damage_col: Some(7),
                ..d()
            },
        ),
        (
            ExcelField::Impact,
            ExcelMapping {
                impact_col: Some(7),
                ..d()
            },
        ),
        (
            ExcelField::Threat,
            ExcelMapping {
                threat_col: Some(7),
                ..d()
            },
        ),
        (
            ExcelField::Category,
            ExcelMapping {
                category_col: Some(7),
                ..d()
            },
        ),
        (
            ExcelField::Feasibility,
            ExcelMapping {
                feasibility_col: Some(7),
                ..d()
            },
        ),
        (
            ExcelField::Treatment,
            ExcelMapping {
                treatment_col: Some(7),
                ..d()
            },
        ),
        (
            ExcelField::Control,
            ExcelMapping {
                control_col: Some(7),
                ..d()
            },
        ),
        (
            ExcelField::Goal,
            ExcelMapping {
                goal_col: Some(7),
                ..d()
            },
        ),
        (
            ExcelField::Claim,
            ExcelMapping {
                claim_col: Some(7),
                ..d()
            },
        ),
        (
            ExcelField::Scales,
            ExcelMapping {
                scales_col: Some(7),
                ..d()
            },
        ),
        (
            ExcelField::ScalingReason,
            ExcelMapping {
                scaling_reason_col: Some(7),
                ..d()
            },
        ),
        (
            ExcelField::Responsible,
            ExcelMapping {
                responsible_col: Some(7),
                ..d()
            },
        ),
    ];
    for (field, expected) in &cases {
        let mut m = ExcelMapping::default();
        field.set_column(&mut m, Some(7));
        assert_eq!(&m, expected, "{field:?}");
        assert_eq!(field.column(&m), Some(7), "{field:?}");
        field.set_column(&mut m, None);
        assert_eq!(m, ExcelMapping::default(), "{field:?}");
    }
    let distinct: HashSet<ExcelField> = ExcelField::ALL.into_iter().collect();
    assert_eq!(distinct.len(), 16);
    let listed: Vec<ExcelField> = cases.iter().map(|(f, _)| *f).collect();
    assert_eq!(listed, ExcelField::ALL.to_vec());
}

#[test]
fn opening_a_workbook_previews_it() {
    let f = fixture();
    let screen = ImportScreen::open("tara.xlsx", f.bytes.clone(), f.empty.project(), "mira", 1)
        .expect("opens");
    let preview = screen.preview().expect("preview");
    assert!(preview.threats_to_add > 0);
    assert!(screen.can_apply());
    assert_eq!(screen.file_name(), "tara.xlsx");
    assert_eq!(screen.bytes(), f.bytes.as_slice());
    assert!(!screen.sheet_names().is_empty());

    let bad = ImportScreen::open(
        "bad.xlsx",
        b"not a workbook".to_vec(),
        f.empty.project(),
        "mira",
        1,
    );
    assert!(bad.is_err());
}

#[test]
fn a_missing_sheet_shows_an_error_and_cannot_apply() {
    let f = fixture();
    let mut screen =
        ImportScreen::open("tara.xlsx", f.bytes, f.empty.project(), "mira", 1).expect("opens");
    screen.choose_sheet("No such sheet", f.empty.project(), "mira", 1);
    assert!(matches!(
        screen.preview(),
        Err(ExcelError::SheetNotFound(name)) if name == "No such sheet"
    ));
    assert!(!screen.can_apply());
    assert!(screen.ops().is_empty());
    assert_eq!(screen.active_sheet(), Some("No such sheet"));
    assert!(screen.headers().is_empty());
}

#[test]
fn refresh_after_import_shows_nothing_new() {
    let f = fixture();
    let mut screen =
        ImportScreen::open("tara.xlsx", f.bytes, f.empty.project(), "mira", 1).expect("opens");
    let mut target = Workspace::empty(Arc::clone(&f.m));
    target
        .apply(screen.ops().to_vec(), Origin::Edit)
        .expect("import applies");
    screen.refresh(target.project(), "mira", 2);
    let preview = screen.preview().expect("preview");
    assert_eq!(preview.assets_to_add, 0);
    assert_eq!(preview.threats_to_add, 0);
}

#[test]
fn read_file_refuses_a_file_over_the_cap() {
    let dir = std::env::temp_dir();
    let pid = std::process::id();
    let small = dir.join(format!("aegis-231a-small-{pid}.xlsx"));
    let large = dir.join(format!("aegis-231a-large-{pid}.xlsx"));
    std::fs::write(&small, b"0123456789").expect("write small");
    std::fs::write(&large, vec![0_u8; MAX_XLSX_BYTES + 1]).expect("write large");

    let small_read = read_file(&small);
    let large_read = read_file(&large);
    let _ = std::fs::remove_file(&small);
    let _ = std::fs::remove_file(&large);

    assert_eq!(small_read.expect("small reads"), b"0123456789".to_vec());
    let err = large_read.expect_err("large is refused");
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
}

#[test]
fn every_label_is_translated() {
    let f = fixture();
    let names = f.m.element_names();
    let screen =
        ImportScreen::open("tara.xlsx", f.bytes, f.empty.project(), "mira", 1).expect("opens");
    for lang in [Language::En, Language::Ja, Language::Pseudo] {
        let catalog = Catalog::load(lang);
        for field in ExcelField::ALL {
            let label = field.label(names, &catalog);
            assert!(
                !label.is_empty() && !label.starts_with('['),
                "{lang:?} {field:?}: {label}"
            );
        }
        let counts = screen.counts(names, &catalog);
        assert_eq!(counts.len(), 10);
        for (label, _) in counts {
            assert!(
                !label.is_empty() && !label.starts_with('['),
                "{lang:?}: {label}"
            );
        }
    }
}
