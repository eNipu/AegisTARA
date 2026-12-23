//! Evidence exports bind the rendered project and scope to a revision.

use std::sync::Arc;

use aegis_client::commands::Edit;
use aegis_client::excel::read_workbook;
use aegis_client::report::{
    EvidenceRevision, ExportKind, ReportContext, ReportOptions, export_evidence_bytes,
};
use aegis_client::workspace::{Origin, Workspace};
use aegis_model::{AssetId, ComponentId, ElementId, Methodology, Project, ThreatId};

const BRAKE: &str = "Brake & Controls";
const BRAKE_THREAT: &str = "Brake pressure spoofing";
const ADAS_THREAT: &str = "ADAS camera blinding";
const SEQ: u64 = 42;
const KINDS: [ExportKind; 5] = [
    ExportKind::Report,
    ExportKind::ReportPdf,
    ExportKind::ReportDocx,
    ExportKind::ReportXlsx,
    ExportKind::RiskRegister,
];

fn workspace() -> Workspace {
    Workspace::empty(Arc::new(Methodology::iso21434_r155().expect("builtin")))
}

fn edit(ws: &mut Workspace, edit: Edit) {
    let ops = edit.to_ops(ws.project(), "mira", 1).expect("build edit");
    ws.apply(ops, Origin::Edit).expect("apply edit");
}

fn fixture() -> Workspace {
    let mut ws = workspace();
    for (name, threat) in [(BRAKE, BRAKE_THREAT), ("ADAS", ADAS_THREAT)] {
        let system = ElementId::new_v7();
        let component = ComponentId::new_v7();
        let asset = AssetId::new_v7();
        for op in [
            Edit::AddSystem {
                id: system,
                name: name.into(),
            },
            Edit::AddComponent {
                id: component,
                name: format!("{name} ECU"),
                parent: None,
            },
            Edit::MoveToSystem {
                components: vec![component],
                system: Some(system),
            },
            Edit::AddAssetBound {
                id: asset,
                name: format!("{name} signal"),
                properties: (0..6).collect(),
                component,
            },
            Edit::AddThreat {
                id: ThreatId::new_v7(),
                name: threat.into(),
                asset,
                category: 0,
            },
        ] {
            edit(&mut ws, op);
        }
    }
    Workspace::new(ws.project().clone(), SEQ)
}

fn context() -> ReportContext {
    ReportContext {
        project: "Vehicle".into(),
        user: "Mira".into(),
        now_ms: 0,
        seq: SEQ,
        unsaved: false,
        community: false,
    }
}

fn options(systems: &[&str]) -> ReportOptions {
    let mut opts = ReportOptions::default();
    opts.profile.sections.cover = false;
    opts.profile.filters.systems = systems.iter().map(|name| (*name).to_owned()).collect();
    opts
}

fn text(ws: &Workspace, kind: ExportKind, opts: &ReportOptions, rev: EvidenceRevision) -> String {
    String::from_utf8(export_evidence_bytes(ws, kind, &context(), opts, rev).expect("evidence"))
        .expect("UTF-8 report")
}

#[test]
fn selected_system_and_calculation_identity_reach_html_csv_and_xlsx() {
    let ws = fixture();
    let opts = options(&[BRAKE]);
    let rev = EvidenceRevision::LocalSaved;
    let project = ws.project();
    let m = project.methodology();
    let digest = project.snapshot_digest().expect("snapshot digest");
    let semantics = aegis_model::ENGINE_SEMANTICS_VERSION.to_string();
    let fields = [
        ("Saved snapshot", digest.as_str()),
        ("System", BRAKE),
        ("Methodology key", m.key()),
        ("Methodology version", m.version()),
        ("Methodology digest", m.pack_digest()),
        (
            "Methodology pin",
            project.methodology_pin().expect("pinned project"),
        ),
        ("Engine version", aegis_model::ENGINE_VERSION),
        ("Engine semantics", semantics.as_str()),
    ];

    let html = text(&ws, ExportKind::Report, &opts, rev);
    assert!(html.contains("<td>System</td><td>Brake &amp; Controls</td>"));
    let identity_at = html.find("Saved snapshot").expect("identity table");
    assert!(identity_at < html.find(BRAKE_THREAT).expect("selected threat"));
    assert!(!html.contains(ADAS_THREAT));

    let csv = text(&ws, ExportKind::RiskRegister, &opts, rev);
    let mut lines = csv.lines();
    assert!(
        lines
            .next()
            .expect("watermark")
            .starts_with("# Confidential.")
    );
    let identity = lines.next().expect("identity");
    assert!(identity.starts_with("# Evidence: "));
    assert!(
        lines
            .next()
            .expect("header")
            .ends_with(",Treatment,Goal or claim,ID")
    );
    let threats: Vec<&str> = lines.filter_map(|row| row.split(',').next()).collect();
    assert_eq!(threats, [BRAKE_THREAT]);

    let bytes = export_evidence_bytes(&ws, ExportKind::ReportXlsx, &context(), &opts, rev)
        .expect("workbook");
    let book = read_workbook(&bytes).expect("parse workbook");
    let evidence = book.sheets.last().expect("last sheet");
    assert_eq!(evidence.name, "Evidence");
    assert_eq!(evidence.headers, ["Field", "Value"]);
    for (label, value) in fields {
        let html_value = value.replace('&', "&amp;");
        assert!(html.contains(&format!("<td>{label}</td><td>{html_value}</td>")));
        assert!(identity.contains(&format!("{label}=\"\"{value}\"\"")));
        assert!(
            evidence
                .rows
                .iter()
                .any(|(_, row)| row.as_slice() == [label, value])
        );
    }
    assert_eq!(evidence.rows.len(), fields.len());
    let register = book
        .sheets
        .iter()
        .find(|sheet| sheet.name == "Risk register")
        .expect("risk sheet");
    assert_eq!(register.rows.len(), 1);
    assert_eq!(register.rows[0].1[1], BRAKE_THREAT);
    assert!(
        !book
            .sheets
            .iter()
            .flat_map(|sheet| &sheet.rows)
            .any(|(_, row)| row.iter().any(|cell| cell == ADAS_THREAT))
    );
}

#[test]
fn whole_project_exports_and_confirmed_sequence() {
    let ws = fixture();
    let opts = options(&[]);
    let rev = EvidenceRevision::ServerConfirmed(SEQ);
    let html = text(&ws, ExportKind::Report, &opts, rev);
    assert!(html.contains("<td>Confirmed server sequence</td><td>42</td>"));
    assert!(html.contains("<td>Scope</td><td>Whole project</td>"));
    assert!(html.contains(BRAKE_THREAT) && html.contains(ADAS_THREAT));

    let csv = text(&ws, ExportKind::RiskRegister, &opts, rev);
    assert!(csv.contains("Confirmed server sequence=\"\"42\"\""));
    assert!(csv.contains("Scope=\"\"Whole project\"\""));
    assert!(csv.contains(BRAKE_THREAT) && csv.contains(ADAS_THREAT));

    let bytes = export_evidence_bytes(&ws, ExportKind::ReportXlsx, &context(), &opts, rev)
        .expect("workbook");
    let book = read_workbook(&bytes).expect("parse workbook");
    let last = book.sheets.last().expect("last sheet");
    assert_eq!(last.name, "Evidence");
    assert!(
        last.rows
            .iter()
            .any(|(_, row)| row.as_slice() == ["Scope", "Whole project"])
    );
    assert!(
        last.rows
            .iter()
            .any(|(_, row)| row.as_slice() == ["Confirmed server sequence", "42"])
    );
    let register = book
        .sheets
        .iter()
        .find(|sheet| sheet.name == "Risk register")
        .expect("risk sheet");
    assert_eq!(register.rows.len(), 2);

    let pdf =
        export_evidence_bytes(&ws, ExportKind::ReportPdf, &context(), &opts, rev).expect("PDF");
    assert!(pdf.starts_with(b"%PDF-"));
    assert!(pdf.ends_with(b"%%EOF\n") || pdf.ends_with(b"%%EOF"));

    let docx =
        export_evidence_bytes(&ws, ExportKind::ReportDocx, &context(), &opts, rev).expect("DOCX");
    assert!(docx.starts_with(b"PK\x03\x04"), "DOCX is an OOXML ZIP");
    let again =
        export_evidence_bytes(&ws, ExportKind::ReportDocx, &context(), &opts, rev).expect("DOCX");
    assert_eq!(docx, again, "export must be deterministic");
    assert_eq!(ExportKind::ReportDocx.extension(), "docx");
    assert_eq!(ExportKind::ReportDocx.audit_name(), "docx-report");
}

#[test]
fn local_identity_tracks_persisted_content_and_reports_legacy_pin_state() {
    let ws = fixture();
    let project = ws.project();
    let m = project.methodology();
    let mut saved = Vec::new();
    project.save(&mut saved).expect("save");
    let loaded = Project::load(saved.as_slice(), Arc::clone(m)).expect("load");
    let original = project.snapshot_digest().expect("original digest");
    assert_eq!(loaded.snapshot_digest().expect("loaded digest"), original);
    let mut reopened = Workspace::new(loaded, 0);
    edit(
        &mut reopened,
        Edit::AddSystem {
            id: ElementId::new_v7(),
            name: "After save".into(),
        },
    );
    saved.clear();
    reopened
        .project()
        .save(&mut saved)
        .expect("save new content");
    let changed = Project::load(saved.as_slice(), Arc::clone(m)).expect("load new content");
    let changed_digest = changed.snapshot_digest().expect("changed digest");
    assert_ne!(original, changed_digest);
    let opts = options(&[]);
    let rev = EvidenceRevision::LocalSaved;
    let html = text(&Workspace::new(changed, 0), ExportKind::Report, &opts, rev);
    assert!(html.contains(&format!("<td>Saved snapshot</td><td>{changed_digest}</td>")));
    assert!(!html.contains(&original));

    let legacy = String::from_utf8(saved).expect("snapshot JSON").replacen(
        &format!(",\"digest\":\"{}\"", m.pack_digest()),
        "",
        1,
    );
    let legacy = Project::load(legacy.as_bytes(), Arc::clone(m)).expect("load legacy");
    let html = text(&Workspace::new(legacy, 0), ExportKind::Report, &opts, rev);
    assert!(html.contains("<td>Methodology pin</td><td>unpinned (legacy)</td>"));
    assert!(html.contains(&format!(
        "<td>Methodology digest</td><td>{}</td>",
        m.pack_digest()
    )));
}

#[test]
fn evidence_rejects_stale_scopes_and_unconfirmed_revisions() {
    let ws = fixture();
    let empty = workspace();
    let opts = options(&[]);
    let ctx = context();
    let draft = ReportContext {
        unsaved: true,
        ..ctx.clone()
    };
    let outdated_ctx = ReportContext {
        seq: SEQ - 1,
        ..ctx.clone()
    };
    let local = EvidenceRevision::LocalSaved;
    let confirmed = EvidenceRevision::ServerConfirmed(SEQ);
    let mut pending = fixture();
    edit(
        &mut pending,
        Edit::AddSystem {
            id: ElementId::new_v7(),
            name: "Pending".into(),
        },
    );
    for kind in KINDS {
        for (workspace, systems) in [
            (&ws, &[BRAKE, "Missing"][..]),
            (&ws, &["Missing"][..]),
            (&empty, &["Missing"][..]),
        ] {
            let err = export_evidence_bytes(workspace, kind, &ctx, &options(systems), local)
                .expect_err("unknown system");
            assert_eq!(
                err.to_string(),
                "The project has no system with a name the evidence asks for"
            );
        }
        assert!(
            export_evidence_bytes(&ws, kind, &draft, &opts, local)
                .expect_err("draft")
                .to_string()
                .contains("saved or confirmed revision")
        );
        for (workspace, context, rev) in [
            (
                &ws,
                &outdated_ctx,
                EvidenceRevision::ServerConfirmed(SEQ - 1),
            ),
            (&ws, &outdated_ctx, confirmed),
            (&pending, &ctx, confirmed),
        ] {
            assert!(
                export_evidence_bytes(workspace, kind, context, &opts, rev)
                    .expect_err("unconfirmed revision")
                    .to_string()
                    .contains("confirmed server sequence")
            );
        }
    }
    assert!(
        export_evidence_bytes(&ws, ExportKind::TreeSvg, &ctx, &opts, local)
            .expect_err("tree SVG")
            .to_string()
            .contains("Tree SVG")
    );
}
