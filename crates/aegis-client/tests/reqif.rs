//! `ReqIF` exchange (INT-01).

use std::sync::Arc;

use aegis_client::reqif::{MAX_REQIF_BYTES, ReqifError, export_reqif, import_reqif};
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
}
