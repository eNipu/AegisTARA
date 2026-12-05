//! `ReqIF` exchange (INT-01).

use std::sync::Arc;

use std::fmt::Write as _;

use aegis_client::reqif::{
    MAX_REQIF_BYTES, MAX_REQIF_OBJECTS, ReqifError, export_reqif, import_reqif,
};
use aegis_client::workspace::{Origin, Workspace};
use aegis_model::{
    ClaimId, ControlId, ElementId, ElementKind, ElementRef, ExternalSystem, GoalId, LinkTarget,
    Methodology, Op, Project, Provenance,
};

fn empty() -> Project {
    Project::new(Arc::new(Methodology::iso21434_r155().expect("builtin")))
}

fn who() -> Provenance {
    Provenance::human("mira", 1)
}

fn sample() -> Project {
    let (goal, control, claim, requirement) = (
        GoalId::new_v7(),
        ControlId::new_v7(),
        ClaimId::new_v7(),
        ElementId::new_v7(),
    );
    let mut p = empty();
    for op in [
        Op::AddSecurityControl {
            id: control,
            name: "Secure boot".into(),
            provenance: who(),
        },
        Op::AddCybersecurityGoal {
            id: goal,
            name: "Updates are <authentic> & \"whole\"".into(),
            controls: Vec::new(),
            provenance: who(),
        },
        Op::LinkGoalControl {
            goal,
            control,
            provenance: who(),
        },
        Op::AddCybersecurityClaim {
            id: claim,
            name: "鍵の盗難は受容する".into(),
            provenance: who(),
        },
        Op::AddElement {
            id: requirement,
            kind: ElementKind::Requirement,
            name: "Verify signatures".into(),
            provenance: who(),
        },
        Op::SetDescription {
            target: ElementRef::Element(requirement),
            text: "First line.\n\tSecond line.".into(),
            provenance: who(),
        },
        Op::LinkElement {
            id: requirement,
            target: LinkTarget::Goal(goal),
            provenance: who(),
        },
        Op::LinkElement {
            id: requirement,
            target: LinkTarget::Control(control),
            provenance: who(),
        },
    ] {
        p.apply(op).expect("sample");
    }
    p
}

fn applied(into: Project, ops: Vec<Op>) -> Project {
    let mut ws = Workspace::new(into, 0);
    ws.apply(ops, Origin::Edit).expect("applies");
    ws.project().clone()
}

/// A fixture a real requirements tool exported, byte for byte; see
/// `tests/fixtures/reqif/README.md` for where each file came from.
fn fixture(name: &str) -> String {
    std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join("reqif")
            .join(name),
    )
    .unwrap_or_else(|error| panic!("fixture {name}: {error}"))
}

#[test]
fn a_round_trip_keeps_ids_names_texts_and_links() {
    let source = sample();
    let file = export_reqif(&source, "Brake <ECU>", 1_792_956_600_000);

    let import = import_reqif(&source, &file, "mira", 2).expect("reads");
    assert!(import.ops.is_empty(), "{:?}", import.ops);
    assert_eq!((import.added, import.updated, import.skipped), (0, 0, 0));

    let import = import_reqif(&empty(), &file, "mira", 2).expect("reads");
    assert_eq!((import.added, import.skipped, import.shortened), (4, 0, 0));
    let loaded = applied(empty(), import.ops);
    assert_eq!(
        export_reqif(&loaded, "Brake <ECU>", 1_792_956_600_000),
        file
    );
}

/// A file shaped like another tool's: its own identifiers and type names,
/// XHTML text, an untitled object and a type this product does not take.
const FOREIGN: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<REQ-IF xmlns="http://www.omg.org/spec/ReqIF/20110401/reqif.xsd" xmlns:x="http://www.w3.org/1999/xhtml">
<CORE-CONTENT><REQ-IF-CONTENT>
<SPEC-TYPES>
 <SPEC-OBJECT-TYPE IDENTIFIER="t1" LONG-NAME="System Requirement"><SPEC-ATTRIBUTES>
  <ATTRIBUTE-DEFINITION-XHTML IDENTIFIER="a-text" LONG-NAME="ReqIF.Text"/>
 </SPEC-ATTRIBUTES></SPEC-OBJECT-TYPE>
 <SPEC-OBJECT-TYPE IDENTIFIER="t2" LONG-NAME="Cybersecurity Goal"><SPEC-ATTRIBUTES>
  <ATTRIBUTE-DEFINITION-STRING IDENTIFIER="a-name" LONG-NAME="ReqIF.Name"/>
 </SPEC-ATTRIBUTES></SPEC-OBJECT-TYPE>
 <SPEC-OBJECT-TYPE IDENTIFIER="t3" LONG-NAME="Heading"/>
</SPEC-TYPES>
<SPEC-OBJECTS>
 <SPEC-OBJECT IDENTIFIER="REQ-7"><TYPE><SPEC-OBJECT-TYPE-REF>t1</SPEC-OBJECT-TYPE-REF></TYPE><VALUES>
  <ATTRIBUTE-VALUE-XHTML><DEFINITION><ATTRIBUTE-DEFINITION-XHTML-REF>a-text</ATTRIBUTE-DEFINITION-XHTML-REF></DEFINITION>
   <THE-VALUE><x:div><x:p>The ECU shall sign.</x:p><x:p>Each <x:b>frame</x:b>.</x:p></x:div></THE-VALUE></ATTRIBUTE-VALUE-XHTML>
 </VALUES></SPEC-OBJECT>
 <SPEC-OBJECT IDENTIFIER="GOAL-1"><TYPE><SPEC-OBJECT-TYPE-REF>t2</SPEC-OBJECT-TYPE-REF></TYPE><VALUES>
  <ATTRIBUTE-VALUE-STRING THE-VALUE="Authentic frames"><DEFINITION><ATTRIBUTE-DEFINITION-STRING-REF>a-name</ATTRIBUTE-DEFINITION-STRING-REF></DEFINITION></ATTRIBUTE-VALUE-STRING>
 </VALUES></SPEC-OBJECT>
 <SPEC-OBJECT IDENTIFIER="H-1"><TYPE><SPEC-OBJECT-TYPE-REF>t3</SPEC-OBJECT-TYPE-REF></TYPE></SPEC-OBJECT>
</SPEC-OBJECTS>
<SPEC-RELATIONS>
 <SPEC-RELATION IDENTIFIER="r1"><SOURCE><SPEC-OBJECT-REF>REQ-7</SPEC-OBJECT-REF></SOURCE><TARGET><SPEC-OBJECT-REF>GOAL-1</SPEC-OBJECT-REF></TARGET></SPEC-RELATION>
 <SPEC-RELATION IDENTIFIER="r2"><SOURCE><SPEC-OBJECT-REF>H-1</SPEC-OBJECT-REF></SOURCE><TARGET><SPEC-OBJECT-REF>GOAL-1</SPEC-OBJECT-REF></TARGET></SPEC-RELATION>
</SPEC-RELATIONS>
</REQ-IF-CONTENT></CORE-CONTENT></REQ-IF>"#;

#[test]
fn a_foreign_file_is_matched_by_its_identifiers_the_next_time() {
    let import = import_reqif(&empty(), FOREIGN, "mira", 2).expect("reads");
    assert_eq!((import.added, import.skipped), (2, 2));
    let p = applied(empty(), import.ops);
    let (id, requirement) = p
        .elements(ElementKind::Requirement)
        .next()
        .expect("requirement");
    let target = ElementRef::Element(id);
    assert_eq!(requirement.name(), "The ECU shall sign.");
    assert_eq!(
        p.description(target),
        Some("The ECU shall sign.\nEach frame.")
    );
    assert_eq!(requirement.links().len(), 1);
    let reference = &p.external_refs(target)[0];
    assert_eq!(
        (reference.system, &*reference.key),
        (ExternalSystem::ReqIf, "REQ-7")
    );

    let again = import_reqif(&p, FOREIGN, "mira", 3).expect("reads");
    assert!(again.ops.is_empty(), "{:?}", again.ops);
    let changed = FOREIGN.replace("Authentic frames", "Authentic messages");
    let update = import_reqif(&p, &changed, "mira", 3).expect("reads");
    assert_eq!((update.added, update.updated), (0, 1));

    let written = export_reqif(&p, "Back", 4);
    assert!(written.contains("IDENTIFIER=\"REQ-7\""));
    assert!(written.contains("IDENTIFIER=\"GOAL-1\""));
}

#[test]
fn hostile_and_wrong_files_are_refused() {
    let read = |file: &str| import_reqif(&empty(), file, "mira", 1);
    let bomb = r#"<?xml version="1.0"?><!DOCTYPE r [<!ENTITY a "aaaa">]><REQ-IF>&a;</REQ-IF>"#;
    assert!(matches!(read(bomb), Err(ReqifError::Xml(_))));
    assert!(matches!(read("<REQ-IF>"), Err(ReqifError::Xml(_))));
    assert!(matches!(read("<other/>"), Err(ReqifError::NotReqif)));
    assert!(matches!(read("<REQ-IF/>"), Err(ReqifError::NotReqif)));
    let deep = format!(
        "<REQ-IF>{}{}</REQ-IF>",
        "<a>".repeat(100_000),
        "</a>".repeat(100_000)
    );
    assert!(matches!(read(&deep), Err(ReqifError::NotReqif)));
    assert!(matches!(
        read(&" ".repeat(MAX_REQIF_BYTES + 1)),
        Err(ReqifError::TooLarge)
    ));
    let twice = FOREIGN.replace("IDENTIFIER=\"H-1\"", "IDENTIFIER=\"GOAL-1\"");
    assert!(matches!(
        read(&twice),
        Err(ReqifError::RepeatedIdentifier(_))
    ));
    // The parser's own caps: nodes, objects and changes per edit.
    let deeper = format!(
        "<REQ-IF>{}{}</REQ-IF>",
        "<a>".repeat(500_002),
        "</a>".repeat(500_002)
    );
    assert!(matches!(read(&deeper), Err(ReqifError::Xml(_))));
    let mut many = String::from("<REQ-IF><CORE-CONTENT><REQ-IF-CONTENT><SPEC-OBJECTS>");
    for i in 0..=MAX_REQIF_OBJECTS {
        let _ = write!(many, "<SPEC-OBJECT IDENTIFIER=\"O{i}\"/>");
    }
    many.push_str("</SPEC-OBJECTS></REQ-IF-CONTENT></CORE-CONTENT></REQ-IF>");
    assert!(matches!(read(&many), Err(ReqifError::TooManyObjects)));
    let mut heavy = String::from(
        "<REQ-IF><CORE-CONTENT><REQ-IF-CONTENT><SPEC-TYPES>\
         <SPEC-OBJECT-TYPE IDENTIFIER=\"t\" LONG-NAME=\"Requirement\"/>\
         </SPEC-TYPES><SPEC-OBJECTS>",
    );
    for i in 0..600 {
        let _ = write!(
            heavy,
            "<SPEC-OBJECT IDENTIFIER=\"X{i}\"><TYPE><SPEC-OBJECT-TYPE-REF>t\
             </SPEC-OBJECT-TYPE-REF></TYPE></SPEC-OBJECT>"
        );
    }
    heavy.push_str("</SPEC-OBJECTS></REQ-IF-CONTENT></CORE-CONTENT></REQ-IF>");
    assert!(matches!(read(&heavy), Err(ReqifError::TooManyChanges(_))));
}

/// The file Siemens Polarion's ReqIF Round-trip extension exported: the
/// System Requirement arrives with its chapter name and text under the
/// tool's own identifier, the Heading is counted as a skipped kind, an
/// identical re-read changes nothing, and the export keeps the tool's
/// identifier — parsed independently of the import.
#[test]
fn a_polarion_export_imports_its_requirement() {
    let file = fixture("tool-a.reqif");
    let import = import_reqif(&empty(), &file, "mira", 2).expect("reads");
    assert_eq!(
        (
            import.added,
            import.updated,
            import.skipped,
            import.shortened
        ),
        (1, 0, 1, 0)
    );
    let p = applied(empty(), import.ops);
    let (id, requirement) = p
        .elements(ElementKind::Requirement)
        .next()
        .expect("requirement");
    let target = ElementRef::Element(id);
    assert_eq!(requirement.name(), "SW: Lorem Ipsum");
    assert_eq!(
        p.description(target),
        Some("The Lorem Ipsum shall do something.")
    );
    let reference = &p.external_refs(target)[0];
    assert_eq!(
        (reference.system, &*reference.key),
        (
            ExternalSystem::ReqIf,
            "rmf-1d312f18-fa7c-4de3-b8f3-ab105179fddf"
        )
    );

    let again = import_reqif(&p, &file, "mira", 3).expect("reads");
    assert!(again.ops.is_empty(), "{:?}", again.ops);

    let written = export_reqif(&p, "Polarion", 4);
    let doc = roxmltree::Document::parse(&written).expect("well formed");
    let kept: Vec<&str> = doc
        .descendants()
        .filter(|n| n.tag_name().name() == "SPEC-OBJECT")
        .filter_map(|n| n.attribute("IDENTIFIER"))
        .collect();
    assert_eq!(kept, ["rmf-1d312f18-fa7c-4de3-b8f3-ab105179fddf"]);
}

/// The file IBM Rational DOORS exported: every requirement arrives with
/// its name and text under the tool's identifier, while objects of a kind
/// this product does not take and links that join two requirements — which
/// no project op can hold — are counted as skipped. An identical re-read
/// changes nothing, and the export keeps the tool's identifier.
#[test]
fn a_doors_export_imports_requirements_and_skips_its_links() {
    let file = fixture("tool-b.reqif");
    let import = import_reqif(&empty(), &file, "mira", 2).expect("reads");
    assert_eq!((import.added, import.updated, import.skipped), (90, 0, 58));
    let p = applied(empty(), import.ops);
    assert_eq!(p.elements(ElementKind::Requirement).count(), 90);
    let (id, ail) = p
        .elements(ElementKind::Requirement)
        .find(|(_, e)| e.name() == "AIL-LAF-0001")
        .expect("AIL-LAF-0001");
    let target = ElementRef::Element(id);
    assert_eq!(
        p.description(target),
        Some(
            "The airplane\nshall be able to detect structural and aerodynamic effects\n\
             resulting from gusts loads as specified in FARxx (or corresponding\n\
             standard) while in dynamic, unanticipated atmospheric turbulence\n\
             conditions."
        )
    );
    let reference = &p.external_refs(target)[0];
    assert_eq!(
        (reference.system, &*reference.key),
        (
            ExternalSystem::ReqIf,
            "_19_0_3_62c020b_1582743343371_6696_42336"
        )
    );
    assert!(ail.links().is_empty());

    let again = import_reqif(&p, &file, "mira", 3).expect("reads");
    assert!(again.ops.is_empty(), "{:?}", again.ops);

    let written = export_reqif(&p, "Doors", 4);
    let doc = roxmltree::Document::parse(&written).expect("well formed");
    let kept: Vec<&str> = doc
        .descendants()
        .filter(|n| n.tag_name().name() == "SPEC-OBJECT")
        .filter_map(|n| n.attribute("IDENTIFIER"))
        .collect();
    assert!(kept.contains(&"_19_0_3_62c020b_1582743343371_6696_42336"));
}

#[test]
fn a_strictdoc_export_preserves_the_requirement_to_goal_relation() {
    const REQ_ID: &str = "REQUIREMENT-3c99991f-9e99-4fae-8f0e-f4a4309f1dfa";
    const GOAL_ID: &str = "GOAL-c373f73e-31cb-4e06-b45e-822f2d81fb82";
    let file = fixture("strictdoc.reqif");
    let import = import_reqif(&empty(), &file, "mira", 2).expect("reads");
    assert_eq!((import.added, import.updated, import.skipped), (2, 0, 0));

    let p = applied(empty(), import.ops);
    let (req_id, requirement) = p
        .elements(ElementKind::Requirement)
        .next()
        .expect("requirement");
    let (_, goal_id, goal) = p.cybersecurity_goals().next().expect("goal");
    let req_target = ElementRef::Element(req_id);
    let goal_target = ElementRef::Goal(goal_id);
    assert_eq!(requirement.name(), "Report status once per minute");
    assert_eq!(goal.name(), "Preserve availability of status updates");
    assert_eq!(
        p.description(req_target),
        Some("Publish a status update at least once per minute.")
    );
    assert_eq!(
        p.description(goal_target),
        Some("Status updates remain available during routine operation.")
    );
    for (target, key) in [(req_target, REQ_ID), (goal_target, GOAL_ID)] {
        let reference = &p.external_refs(target)[0];
        assert_eq!(
            (reference.system, &*reference.key),
            (ExternalSystem::ReqIf, key)
        );
    }
    assert_eq!(requirement.links(), [LinkTarget::Goal(goal_id)]);

    let again = import_reqif(&p, &file, "mira", 3).expect("reads");
    assert!(again.ops.is_empty(), "{:?}", again.ops);
    let written = export_reqif(&p, "StrictDoc", 4);
    let doc = roxmltree::Document::parse(&written).expect("well formed");
    let relation = doc
        .descendants()
        .find(|n| n.has_tag_name("SPEC-RELATION"))
        .expect("exported relation");
    let endpoint = |name| {
        relation
            .children()
            .find(|n| n.has_tag_name(name))
            .and_then(|n| n.first_element_child())
            .and_then(|n| n.text())
    };
    assert_eq!(endpoint("SOURCE"), Some(REQ_ID));
    assert_eq!(endpoint("TARGET"), Some(GOAL_ID));
}
