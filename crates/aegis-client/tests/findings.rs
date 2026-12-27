//! Findings of a security test become verification records, and a retest
//! updates them (ADR 0080).

use aegis_client::commands::Edit;
use aegis_client::demo::demo_workspace;
use aegis_client::findings::{
    Change, FindingStatus, FindingsError, FindingsScreen, read_findings, status_of, target_label,
    tests_of,
};
use aegis_client::i18n::{Catalog, Language};
use aegis_client::pages::problems;
use aegis_client::view::Selection;
use aegis_client::workspace::{Origin, Workspace};
use aegis_model::{ElementId, ElementRef, LinkTarget, ProvenanceSource};

/// 2026-12-23 and three weeks later.
const REPORT_MS: u64 = 1_798_000_000_000;
const RETEST_MS: u64 = REPORT_MS + 21 * 86_400_000;

fn sample(name: &str) -> Vec<u8> {
    let dir = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/manual/samples/findings"
    );
    std::fs::read(format!("{dir}/{name}")).expect("the sample file")
}

fn screen(ws: &Workspace, name: &str, bytes: &[u8]) -> FindingsScreen {
    FindingsScreen::new(read_findings(name, bytes).expect("reads"), ws.project())
}

fn import(ws: &mut Workspace, screen: &FindingsScreen, words: &Catalog, now_ms: u64) {
    let edit = screen.edit(ws.project(), words, now_ms).expect("an edit");
    let ops = edit.to_ops(ws.project(), "mira", now_ms).expect("ops");
    ws.apply_labeled(ops, Origin::Edit, edit.bulk_label())
        .expect("applies");
}

fn record(ws: &Workspace, key: &str) -> ElementId {
    let project = ws.project();
    project
        .elements(aegis_model::ElementKind::Verification)
        .map(|(id, _)| id)
        .find(|id| {
            let refs = project.external_refs(ElementRef::Element(*id));
            refs.iter().any(|r| &*r.key == key)
        })
        .expect("the record")
}

fn labels(ws: &Workspace, targets: impl IntoIterator<Item = LinkTarget>) -> Vec<String> {
    targets
        .into_iter()
        .filter_map(|t| target_label(ws.project(), t))
        .map(|l| l.split(' ').next().unwrap_or_default().to_owned())
        .collect()
}

#[test]
fn a_report_becomes_records_and_the_retest_updates_them() {
    for language in [Language::En, Language::Ja] {
        let words = Catalog::load(language);
        let mut ws = demo_workspace(language);
        let before = ws.project().clone();
        let warnings = problems(&ws).len();
        let code = language.code();

        let name = format!("report-{code}.csv");
        let first = screen(&ws, &name, &sample(&name));
        assert_eq!(first.file().findings.len(), 3);
        assert_eq!(first.file().left_out, 1, "the false positive");
        assert!(
            first
                .rows()
                .all(|(_, r)| r.change == Change::New && r.taken)
        );
        let (_, replay) = first.rows().next().expect("a row");
        assert_eq!(labels(&ws, replay.targets.iter().copied()), ["T00", "SC08"]);
        assert_eq!(first.unlinked(), 1, "MM-03 names nothing");
        import(&mut ws, &first, &words, REPORT_MS);

        let project = ws.project();
        let (replay, update) = (record(&ws, "MM-01"), record(&ws, "MM-02"));
        assert_eq!(status_of(project, replay), Some(FindingStatus::StillThere));
        let element = project.element(replay).expect("record");
        assert_eq!(element.provenance().source(), ProvenanceSource::Import);
        let text = project
            .description(ElementRef::Element(replay))
            .expect("text");
        assert!(text.contains("CWE-294") && text.contains("replay-01.pcap"));
        assert!(text.contains(&first.file().sha256), "{text}");
        let threat = element
            .links()
            .iter()
            .find_map(|l| match l {
                LinkTarget::Threat(id) => Some(*id),
                _ => None,
            })
            .expect("linked to the threat");
        // The project now says that a test got through, at the threat itself.
        let rows = problems(&ws);
        assert_eq!(rows.len(), warnings + 3);
        let title = element.name();
        let row = rows
            .iter()
            .find(|r| r.text.contains(title))
            .expect("a problem");
        assert_eq!(row.target, Some(Selection::Threat(threat)));
        let tests = tests_of(project, LinkTarget::Threat(threat), &words);
        assert!(
            tests
                .iter()
                .any(|t| t.label.contains(title) && t.status == Some(FindingStatus::StillThere)),
            "{tests:?}"
        );

        // The same file again changes nothing.
        let again = screen(&ws, &name, &sample(&name));
        assert!(
            again
                .rows()
                .all(|(_, r)| matches!(r.change, Change::Known { .. }) && !r.taken)
        );
        assert_eq!(again.edit(ws.project(), &words, REPORT_MS), None);

        // The retest: one fixed, one still there, one not looked at.
        let name = format!("retest-{code}.csv");
        let second = screen(&ws, &name, &sample(&name));
        let visual = |id| ws.project().element_visual_id(id).expect("short ID");
        assert_eq!(second.missing(), [visual(record(&ws, "MM-03"))]);
        let (_, row) = second.rows().next().expect("a row");
        assert_eq!(
            row.change,
            Change::Update {
                visual_id: visual(replay),
                before: Some(FindingStatus::StillThere),
                other_title: None,
            }
        );
        let count = ws
            .project()
            .element_count(aegis_model::ElementKind::Verification);
        import(&mut ws, &second, &words, RETEST_MS);
        let project = ws.project();
        assert_eq!(
            project.element_count(aegis_model::ElementKind::Verification),
            count,
            "no second record"
        );
        assert_eq!(status_of(project, replay), Some(FindingStatus::Fixed));
        assert_eq!(status_of(project, update), Some(FindingStatus::StillThere));
        let text = project
            .description(ElementRef::Element(replay))
            .expect("text");
        assert!(text.contains(&first.file().sha256) && text.contains(&second.file().sha256));
        assert!(text.contains("CWE-294"), "the first report's words stay");
        assert_eq!(problems(&ws).len(), warnings + 2);

        // Each import is one step to undo.
        ws.undo().expect("undo");
        assert_eq!(
            status_of(ws.project(), replay),
            Some(FindingStatus::StillThere)
        );
        ws.undo().expect("undo");
        assert!(*ws.project() == before);
    }
}

#[test]
fn the_user_chooses_what_a_finding_is_about_and_what_is_taken() {
    let words = Catalog::load(Language::En);
    let mut ws = demo_workspace(Language::En);
    let mut s = screen(&ws, "report-en.csv", &sample("report-en.csv"));
    let threat = |ws: &Workspace, n: usize| {
        let (_, id, _) = ws.project().threat_scenarios().nth(n).expect("a threat");
        LinkTarget::Threat(id)
    };
    s.set_target(2, threat(&ws, 5), true, ws.project());
    s.set_target(0, threat(&ws, 0), false, ws.project());
    s.set_taken(1, false, ws.project());
    assert_eq!((s.count(), s.unlinked()), (2, 0));
    import(&mut ws, &s, &words, REPORT_MS);
    let links = |ws: &Workspace, key| {
        let e = ws.project().element(record(ws, key)).expect("record");
        labels(ws, e.links().iter().copied())
    };
    assert_eq!(links(&ws, "MM-01"), ["SC08"]);
    assert_eq!(links(&ws, "MM-03"), ["T05"]);

    // The retest keeps the links the user chose, whatever the file says, and
    // the user can still change them.
    let mut s = screen(&ws, "retest-en.csv", &sample("retest-en.csv"));
    let (_, row) = s.rows().next().expect("a row");
    assert_eq!(labels(&ws, row.targets.iter().copied()), ["SC08"]);
    s.set_target(0, threat(&ws, 0), true, ws.project());
    import(&mut ws, &s, &words, RETEST_MS);
    assert_eq!(links(&ws, "MM-01"), ["T00", "SC08"]);
}

#[test]
fn a_file_with_many_findings_is_imported_in_parts() {
    let words = Catalog::load(Language::En);
    let mut ws = demo_workspace(Language::En);
    let mut csv = String::from("id;title;threat id\n");
    for n in 0..400 {
        csv.push_str(&format!("F-{n};Finding {n};T0{}\n", n % 10));
    }
    let mut steps = 0;
    loop {
        let s = screen(&ws, "scan.csv", csv.as_bytes());
        if s.count() == 0 {
            break;
        }
        assert!(s.count_now() > 100 || s.count_now() == s.count());
        import(&mut ws, &s, &words, REPORT_MS);
        steps += 1;
    }
    assert!((2..=4).contains(&steps), "{steps}");
    let edit = Edit::RecordFindings(Vec::new());
    assert!(
        edit.to_ops(ws.project(), "mira", 1)
            .expect("ops")
            .is_empty()
    );
}

#[test]
fn sarif_results_are_read() {
    let sarif = serde_json::json!({
        "version": "2.1.0",
        "runs": [{
            "tool": {"driver": {"name": "scan", "rules": [
                {"id": "replay", "shortDescription": {"text": "Replay is accepted"},
                 "help": {"text": "Use a counter."},
                 "properties": {"security-severity": "8.1", "tags": ["external/cwe/cwe-294"]}},
                {"id": "banner", "name": "Version shown"}
            ]}},
            "results": [
                {"ruleId": "replay", "ruleIndex": 0, "level": "error",
                 "message": {"text": "unlock() never checks the counter, see T03."},
                 "fingerprints": {"v1": "abc"},
                 "locations": [{"physicalLocation": {
                     "artifactLocation": {"uri": "src/unlock.c"}, "region": {"startLine": 42}}}]},
                {"ruleId": "banner", "level": "note", "baselineState": "absent",
                 "message": {"text": "gone"}},
                {"ruleId": "banner", "level": "note", "message": {"text": "dismissed"},
                 "suppressions": [{"kind": "external", "status": "accepted"}]},
                {"ruleId": "other", "kind": "review", "message": {"text": "Look here\nmore"}}
            ]
        }]
    });
    let file = read_findings("scan.sarif", sarif.to_string().as_bytes()).expect("reads");
    assert_eq!((file.findings.len(), file.left_out), (3, 1));
    let f = &file.findings[0];
    assert_eq!(
        (f.id.as_str(), f.title.as_str(), f.severity.as_str()),
        ("abc", "Replay is accepted", "8.1")
    );
    assert_eq!(
        (f.place.as_str(), f.weakness.as_str(), f.advice.as_str()),
        ("src/unlock.c:42", "CWE-294", "Use a counter.")
    );
    let status: Vec<_> = file.findings.iter().map(|f| f.status).collect();
    assert_eq!(
        status,
        [
            FindingStatus::StillThere,
            FindingStatus::Fixed,
            FindingStatus::Unclear
        ]
    );
    assert_eq!(file.findings[2].title, "Look here");

    let ws = demo_workspace(Language::En);
    let s = FindingsScreen::new(file, ws.project());
    let (_, row) = s.rows().next().expect("a row");
    assert_eq!(labels(&ws, row.targets.iter().copied()), ["T03"]);
}

#[test]
fn json_lists_and_several_places_are_read() {
    let list = serde_json::json!({"findings": [
        {"finding_id": 7, "Name": "Open port", "CVSS Score": 5.3, "asset": "gateway",
         "status": "fixed", "references": ["x"], "link": "javascript:alert(1)"},
        {"finding_id": 7, "Name": "Open port", "asset": "display", "status": "confirmed",
         "evidence": [{"file": "scan.txt"}]},
        {"Name": "No identifier", "status": "half done"},
        {"severity": "High"}
    ]});
    let file = read_findings("list.json", list.to_string().as_bytes()).expect("reads");
    assert_eq!((file.findings.len(), file.left_out), (2, 1));
    let port = &file.findings[0];
    assert_eq!((port.id.as_str(), port.severity.as_str()), ("7", "5.3"));
    assert_eq!(port.place, "gateway, display");
    assert_eq!(
        port.status,
        FindingStatus::StillThere,
        "fixed in one place only"
    );
    assert_eq!(port.url, "", "only web addresses are links");
    assert_eq!(file.findings[1].status, FindingStatus::Unclear);
    assert!(file.findings[1].id.starts_with("made-"));
}

#[test]
fn a_file_that_is_no_list_of_findings_says_why() {
    let read = |bytes: &[u8]| read_findings("x", bytes).expect_err("refused");
    assert_eq!(read(b""), FindingsError::NoTitle);
    assert_eq!(read(b"a,b\n1,2\n"), FindingsError::NoTitle);
    assert_eq!(read(b"title\n"), FindingsError::Empty);
    assert_eq!(read(b"{\"runs\": []}"), FindingsError::Empty);
    assert_eq!(read(b"[1, 2]"), FindingsError::UnknownFormat);
    assert_eq!(read(b"{ not json"), FindingsError::UnknownFormat);
    assert_eq!(read(b"PK not a workbook"), FindingsError::UnknownFormat);
    assert_eq!(read(&[0x8c, 0x8f, 0x96, 0xbc]), FindingsError::NotUtf8);
    let many = "title\n".to_owned() + &"x\n".repeat(1_001);
    assert_eq!(read(many.as_bytes()), FindingsError::TooMany);
    let words = Catalog::load(Language::Ja);
    assert!(
        words
            .tr(FindingsError::NotUtf8.message_id())
            .contains("UTF-8")
    );
}

/// Hostile text stays text: no control characters, no endless fields.
#[test]
fn long_and_strange_texts_are_cut_to_what_the_project_takes() {
    let words = Catalog::load(Language::En);
    let mut ws = demo_workspace(Language::En);
    let long = "あ".repeat(20_000);
    let list = serde_json::json!([{
        "id": long, "title": format!("a\u{0}\u{7}b {long}"), "description": long,
        "remediation": long, "location": long, "severity": long, "evidence": long,
        "url": format!("https://example.com/{long}")
    }]);
    let bytes = list.to_string();
    for (n, now) in [REPORT_MS, RETEST_MS].into_iter().enumerate() {
        // Another file each time, so that it counts as a retest.
        let text = format!("{bytes}{}", " ".repeat(n));
        let s = screen(&ws, &long, text.as_bytes());
        import(&mut ws, &s, &words, now);
    }
    let bad = "title,description\n\"<script>alert(1)</script>\",\"=cmd|' /C calc'!A0\"\n";
    let s = screen(&ws, "bad.csv", bad.as_bytes());
    import(&mut ws, &s, &words, REPORT_MS);
}

#[test]
fn a_finding_of_another_tester_with_the_same_number_is_told_apart() {
    let words = Catalog::load(Language::En);
    let mut ws = demo_workspace(Language::En);
    let first = b"ID,Title,Status\n1,Old command works,Open\n";
    let s = screen(&ws, "a.csv", first);
    import(&mut ws, &s, &words, REPORT_MS);
    let other = b"ID,Title,Status\n1,Debug port open,Open\n";
    let s = screen(&ws, "b.csv", other);
    let (_, row) = s.rows().next().expect("a row");
    let Change::Update { other_title, .. } = &row.change else {
        panic!("{:?}", row.change)
    };
    assert_eq!(other_title.as_deref(), Some("Old command works"));
}

/// The plan comes back with two answers; the rest was not tested.
#[test]
fn the_testers_answers_in_a_test_plan_find_their_threats() {
    use aegis_client::report::{
        ExportKind, ReportContext, ReportLanguage, ReportOptions, export_report_bytes,
    };
    for (language, report, worked, held) in [
        (
            Language::En,
            ReportLanguage::English,
            "Vulnerable",
            "Passed",
        ),
        (
            Language::Ja,
            ReportLanguage::Japanese,
            "再現する",
            "再現しない",
        ),
    ] {
        let words = Catalog::load(language);
        let ws = demo_workspace(language);
        let mut options = ReportOptions::default();
        options.profile.language = report;
        let context = ReportContext {
            project: "Museum".to_owned(),
            user: "mira".to_owned(),
            now_ms: REPORT_MS,
            seq: 0,
            unsaved: false,
            community: false,
        };
        let kind = ExportKind::TestPlan;
        let plan = export_report_bytes(&ws, kind, &context, &options, None, false).expect("a plan");

        if let Some(dir) = std::env::var_os("AEGIS_KEEP_REPORTS") {
            let name = format!("test-plan-{}.xlsx", language.code());
            std::fs::write(std::path::Path::new(&dir).join(name), &plan).expect("kept");
        }

        // Untouched, it holds no findings.
        let file = read_findings("plan.xlsx", &plan).expect("reads");
        assert_eq!(file.findings, []);
        let all = file.left_out;
        let requirements = ws
            .project()
            .elements(aegis_model::ElementKind::Requirement)
            .count();
        assert!(all > requirements, "threats and requirements");

        let not_tested = words.tr("test-plan-not-tested");
        let mut parts = crate::zip::unzip(&plan);
        for (name, bytes) in &mut parts {
            if name == "xl/worksheets/sheet1.xml" {
                let text = String::from_utf8(std::mem::take(bytes)).expect("text");
                let cell = |word: &str| format!("<t>{word}</t>");
                assert_eq!(text.matches(&cell(&not_tested)).count(), all);
                let text = text.replacen(&cell(&not_tested), &cell(worked), 1);
                *bytes = text
                    .replacen(&cell(&not_tested), &cell(held), 1)
                    .into_bytes();
            }
        }
        let back = screen(&ws, "plan.xlsx", &crate::zip::zip(&parts));
        assert_eq!(back.file().left_out, all - 2);
        let rows: Vec<_> = back.rows().collect();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].0.status, FindingStatus::StillThere);
        assert_eq!(rows[1].0.status, FindingStatus::Fixed);
        // Each is linked to its threat and the control that should stop it.
        let about = |ix: usize| labels(&ws, rows[ix].1.targets.iter().copied()).join(" ");
        assert_eq!([about(0), about(1)], ["T00 SC08", "T03 SC06 SC07"]);
    }
}
