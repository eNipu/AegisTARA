//! `ReqIF` exchange of goals, requirements, controls and claims (INT-01).
//!
//! An element keeps one identifier across exchanges: the one it arrived with
//! (stored as its `ReqIF` external reference), else `_` and its ID. An import
//! adds and updates; it never removes an element, a text or a link.
//!
//! A file is untrusted: its size, node count and object count are capped,
//! document type declarations are refused, and the batch it turns into is
//! tried on a copy of the project before it is returned.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::Arc;

use aegis_model::{
    ClaimId, ControlId, ElementId, ElementKind, ElementRef, ExternalRef, ExternalSystem, GoalId,
    LinkTarget, MAX_DESCRIPTION_CHARS, MAX_EXTERNAL_KEY_CHARS, MAX_NAME_CHARS, ModelError, Op,
    Project, Provenance,
};
use roxmltree::{Document, Node, ParsingOptions};

use crate::workspace::MAX_SUBMIT_OPS;

/// Largest file read, in bytes.
pub const MAX_REQIF_BYTES: usize = 16 * 1024 * 1024;
/// Most XML nodes in a file.
pub const MAX_REQIF_NODES: u32 = 500_000;
/// Most objects in a file.
pub const MAX_REQIF_OBJECTS: usize = 5_000;

const NAMESPACE: &str = "http://www.omg.org/spec/ReqIF/20110401/reqif.xsd";

/// The element kinds exchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Kind {
    Goal,
    Requirement,
    Control,
    Claim,
}

impl Kind {
    const ALL: [Kind; 4] = [Kind::Goal, Kind::Requirement, Kind::Control, Kind::Claim];

    fn type_id(self) -> &'static str {
        match self {
            Kind::Goal => "OT-goal",
            Kind::Requirement => "OT-requirement",
            Kind::Control => "OT-control",
            Kind::Claim => "OT-claim",
        }
    }

    fn type_name(self) -> &'static str {
        match self {
            Kind::Goal => "Cybersecurity goal",
            Kind::Requirement => "Cybersecurity requirement",
            Kind::Control => "Security control",
            Kind::Claim => "Cybersecurity claim",
        }
    }

    /// The kind a file's object type name means. "Requirement" is looked for
    /// first, so "Goal requirement" is a requirement.
    fn of_type_name(name: &str) -> Option<Kind> {
        let name = name.to_lowercase();
        [
            ("requirement", Kind::Requirement),
            ("goal", Kind::Goal),
            ("control", Kind::Control),
            ("claim", Kind::Claim),
        ]
        .into_iter()
        .find_map(|(word, kind)| name.contains(word).then_some(kind))
    }
}

/// Why a file cannot be imported.
#[derive(Debug, thiserror::Error)]
pub enum ReqifError {
    /// The file is larger than [`MAX_REQIF_BYTES`].
    #[error("the file is larger than {MAX_REQIF_BYTES} bytes")]
    TooLarge,
    /// The file is not well-formed XML, has a document type declaration, or
    /// has more than [`MAX_REQIF_NODES`] nodes.
    #[error("the file cannot be read: {0}")]
    Xml(#[from] roxmltree::Error),
    /// The XML is not a `ReqIF` document.
    #[error("the file is not a ReqIF document")]
    NotReqif,
    /// The file has more than [`MAX_REQIF_OBJECTS`] objects.
    #[error("the file has more than {MAX_REQIF_OBJECTS} objects")]
    TooManyObjects,
    /// Two objects share an identifier.
    #[error("two objects have the identifier {0:?}")]
    RepeatedIdentifier(String),
    /// The changes do not fit one edit.
    #[error("the import needs {0} changes, more than one edit takes ({MAX_SUBMIT_OPS})")]
    TooManyChanges(usize),
    /// The project refuses a change.
    #[error("the project refuses the import: {0}")]
    Refused(#[from] ModelError),
}

/// What an import would do.
#[derive(Debug)]
pub struct Import {
    /// The batch to apply; one undo step.
    pub ops: Vec<Op>,
    /// Elements it adds.
    pub added: usize,
    /// Existing elements whose name or text it changes.
    pub updated: usize,
    /// Objects of a type that is none of the four, and relations that join no
    /// pair the project can link.
    pub skipped: usize,
    /// Names and texts cut to the project's limits.
    pub shortened: usize,
}

// ---- export ----

/// Text safe in XML content and attribute values; characters XML 1.0 cannot
/// hold are dropped.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            '\t' => out.push_str("&#9;"),
            c if c < ' ' || c == '\u{fffe}' || c == '\u{ffff}' => {}
            c => out.push(c),
        }
    }
    out
}

fn timestamp(ms: u64) -> String {
    let seconds = ms / 1000;
    let days = i64::try_from(seconds / 86_400).unwrap_or(0);
    let (year, month, day) = crate::time::civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        seconds / 3600 % 24,
        seconds / 60 % 60,
        seconds % 60
    )
}

/// Whether `key` can be written as an XML ID.
fn is_xml_id(key: &str) -> bool {
    let mut chars = key.chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && chars.all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// Whether the export uses `key` for something that is not an object.
fn is_reserved(key: &str) -> bool {
    ["HEADER", "SPEC", "ST-list", "DT-string"].contains(&key)
        || ["OT-", "RT-", "REL-", "SH-"]
            .iter()
            .any(|prefix| key.starts_with(prefix))
}

fn reqif_key(project: &Project, target: ElementRef) -> Option<&str> {
    project
        .external_refs(target)
        .iter()
        .find(|r| r.system == ExternalSystem::ReqIf)
        .map(|r| &*r.key)
}

/// Every exchanged element with its name, in project order per kind.
fn elements(project: &Project) -> Vec<(Kind, ElementRef, String, &str)> {
    let goals = project
        .cybersecurity_goals()
        .map(|(_, id, g)| (Kind::Goal, ElementRef::Goal(id), id.to_string(), g.name()));
    let requirements = project.elements(ElementKind::Requirement).map(|(id, e)| {
        (
            Kind::Requirement,
            ElementRef::Element(id),
            id.to_string(),
            e.name(),
        )
    });
    let controls = project.security_controls().map(|(_, id, c)| {
        (
            Kind::Control,
            ElementRef::Control(id),
            id.to_string(),
            c.name(),
        )
    });
    let claims = project
        .cybersecurity_claims()
        .map(|(_, id, c)| (Kind::Claim, ElementRef::Claim(id), id.to_string(), c.name()));
    goals
        .chain(requirements)
        .chain(controls)
        .chain(claims)
        .collect()
}

/// The links between exchanged elements: relation type, source and target.
fn relations(project: &Project) -> Vec<(&'static str, ElementRef, ElementRef)> {
    let mut out = Vec::new();
    for (id, e) in project.elements(ElementKind::Requirement) {
        for &link in e.links() {
            match link {
                LinkTarget::Goal(g) => {
                    out.push(("RT-refines", ElementRef::Element(id), ElementRef::Goal(g)));
                }
                LinkTarget::Control(c) => out.push((
                    "RT-implements",
                    ElementRef::Control(c),
                    ElementRef::Element(id),
                )),
                _ => {}
            }
        }
    }
    for (_, id, goal) in project.cybersecurity_goals() {
        for &control in goal.controls() {
            if let Some(c) = project.security_control_id(control) {
                out.push(("RT-uses", ElementRef::Goal(id), ElementRef::Control(c)));
            }
        }
    }
    out
}

/// The project's goals, requirements, controls and claims as a `ReqIF` 1.2
/// document titled `title`. Time O(elements x log n + links).
#[must_use]
pub fn export_reqif(project: &Project, title: &str, now_ms: u64) -> String {
    let at = timestamp(now_ms);
    let items = elements(project);
    let mut used = HashSet::new();
    let ids: HashMap<ElementRef, String> = items
        .iter()
        .map(|(_, target, own, _)| {
            let identifier = reqif_key(project, *target)
                .filter(|k| is_xml_id(k) && !is_reserved(k) && !used.contains(*k))
                .map_or_else(|| format!("_{own}"), str::to_owned);
            used.insert(identifier.clone());
            (*target, identifier)
        })
        .collect();
    let mut x = String::new();
    // Writing to a String cannot fail.
    let _ = write!(
        x,
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<REQ-IF xmlns=\"{NAMESPACE}\">\n\
<THE-HEADER><REQ-IF-HEADER IDENTIFIER=\"HEADER\"><CREATION-TIME>{at}</CREATION-TIME>\
<REQ-IF-TOOL-ID>AegisTARA</REQ-IF-TOOL-ID><REQ-IF-VERSION>1.0</REQ-IF-VERSION>\
<SOURCE-TOOL-ID>AegisTARA</SOURCE-TOOL-ID><TITLE>{title}</TITLE></REQ-IF-HEADER></THE-HEADER>\n\
<CORE-CONTENT><REQ-IF-CONTENT>\n\
<DATATYPES><DATATYPE-DEFINITION-STRING IDENTIFIER=\"DT-string\" LAST-CHANGE=\"{at}\" \
LONG-NAME=\"String\" MAX-LENGTH=\"{MAX_DESCRIPTION_CHARS}\"/></DATATYPES>\n<SPEC-TYPES>\n",
        title = escape(title)
    );
    for kind in Kind::ALL {
        let t = kind.type_id();
        let _ = write!(
            x,
            "<SPEC-OBJECT-TYPE IDENTIFIER=\"{t}\" LAST-CHANGE=\"{at}\" LONG-NAME=\"{}\"><SPEC-ATTRIBUTES>",
            kind.type_name()
        );
        for (suffix, long) in [("name", "ReqIF.Name"), ("text", "ReqIF.Text")] {
            let _ = write!(
                x,
                "<ATTRIBUTE-DEFINITION-STRING IDENTIFIER=\"{t}-{suffix}\" LAST-CHANGE=\"{at}\" \
LONG-NAME=\"{long}\"><TYPE><DATATYPE-DEFINITION-STRING-REF>DT-string\
</DATATYPE-DEFINITION-STRING-REF></TYPE></ATTRIBUTE-DEFINITION-STRING>"
            );
        }
        x.push_str("</SPEC-ATTRIBUTES></SPEC-OBJECT-TYPE>\n");
    }
    for (id, long) in [
        ("RT-refines", "refines"),
        ("RT-implements", "implements"),
        ("RT-uses", "uses"),
    ] {
        let _ = writeln!(
            x,
            "<SPEC-RELATION-TYPE IDENTIFIER=\"{id}\" LAST-CHANGE=\"{at}\" LONG-NAME=\"{long}\"/>"
        );
    }
    let _ = write!(
        x,
        "<SPECIFICATION-TYPE IDENTIFIER=\"ST-list\" LAST-CHANGE=\"{at}\" LONG-NAME=\"Specification\"/>\n\
</SPEC-TYPES>\n<SPEC-OBJECTS>\n"
    );
    for (kind, target, _, name) in &items {
        let t = kind.type_id();
        let _ = write!(
            x,
            "<SPEC-OBJECT IDENTIFIER=\"{}\" LAST-CHANGE=\"{at}\"><TYPE><SPEC-OBJECT-TYPE-REF>{t}\
</SPEC-OBJECT-TYPE-REF></TYPE><VALUES>",
            ids[target]
        );
        let text = project.description(*target).unwrap_or_default();
        for (suffix, value) in [("name", *name), ("text", text)] {
            let _ = write!(
                x,
                "<ATTRIBUTE-VALUE-STRING THE-VALUE=\"{}\"><DEFINITION>\
<ATTRIBUTE-DEFINITION-STRING-REF>{t}-{suffix}</ATTRIBUTE-DEFINITION-STRING-REF>\
</DEFINITION></ATTRIBUTE-VALUE-STRING>",
                escape(value)
            );
        }
        x.push_str("</VALUES></SPEC-OBJECT>\n");
    }
    x.push_str("</SPEC-OBJECTS>\n<SPEC-RELATIONS>\n");
    for (i, (kind, source, target)) in relations(project).iter().enumerate() {
        let (Some(source), Some(target)) = (ids.get(source), ids.get(target)) else {
            continue;
        };
        let _ = writeln!(
            x,
            "<SPEC-RELATION IDENTIFIER=\"REL-{i}\" LAST-CHANGE=\"{at}\"><SOURCE><SPEC-OBJECT-REF>{source}\
</SPEC-OBJECT-REF></SOURCE><TARGET><SPEC-OBJECT-REF>{target}</SPEC-OBJECT-REF></TARGET><TYPE>\
<SPEC-RELATION-TYPE-REF>{kind}</SPEC-RELATION-TYPE-REF></TYPE></SPEC-RELATION>"
        );
    }
    let _ = write!(
        x,
        "</SPEC-RELATIONS>\n<SPECIFICATIONS><SPECIFICATION IDENTIFIER=\"SPEC\" LAST-CHANGE=\"{at}\" \
LONG-NAME=\"{}\"><TYPE><SPECIFICATION-TYPE-REF>ST-list</SPECIFICATION-TYPE-REF></TYPE><CHILDREN>\n",
        escape(title)
    );
    for (i, (_, target, _, _)) in items.iter().enumerate() {
        let _ = writeln!(
            x,
            "<SPEC-HIERARCHY IDENTIFIER=\"SH-{i}\" LAST-CHANGE=\"{at}\"><OBJECT><SPEC-OBJECT-REF>{}\
</SPEC-OBJECT-REF></OBJECT></SPEC-HIERARCHY>",
            ids[target]
        );
    }
    x.push_str(
        "</CHILDREN></SPECIFICATION></SPECIFICATIONS>\n</REQ-IF-CONTENT></CORE-CONTENT>\n</REQ-IF>\n",
    );
    x
}

// ---- import ----

fn child<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    node.children().find(|c| c.tag_name().name() == name)
}

/// The identifier a `<X><..-REF>id</..-REF></X>` child names.
fn reference<'a>(node: Node<'a, '_>, wrapper: &str) -> Option<&'a str> {
    child(node, wrapper)?
        .children()
        .find(Node::is_element)?
        .text()
        .map(str::trim)
}

/// The text of rich content: its text nodes, with a line break after each
/// block.
fn rich_text(node: Node<'_, '_>) -> String {
    let mut out = String::new();
    for n in node.descendants() {
        if let Some(text) = n.text().filter(|_| n.is_text()) {
            // Layout white space between tags is not content.
            if !(text.trim().is_empty() && text.contains('\n')) {
                out.push_str(text);
            }
        } else if matches!(n.tag_name().name(), "br" | "p" | "div" | "li" | "tr")
            && !out.is_empty()
            && !out.ends_with('\n')
        {
            out.push('\n');
        }
    }
    out
}

/// `text` without control characters other than line breaks and tabs, trimmed
/// and cut to `max` chars; whether it was cut.
fn fitted(text: &str, max: usize) -> (String, bool) {
    let clean: String = text
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .chars()
        .filter(|&c| !c.is_control() || c == '\n' || c == '\t')
        .collect();
    let trimmed = clean.trim();
    let cut = trimmed.chars().count() > max;
    (trimmed.chars().take(max).collect(), cut)
}

struct Object<'a> {
    identifier: &'a str,
    kind: Kind,
    name: String,
    text: String,
}

fn read_objects<'a>(
    content: Node<'a, '_>,
    import: &mut Import,
) -> Result<Vec<Object<'a>>, ReqifError> {
    let mut types = HashMap::new();
    let mut attributes = HashMap::new();
    for t in child(content, "SPEC-TYPES")
        .into_iter()
        .flat_map(|n| n.children())
        .filter(|n| n.tag_name().name() == "SPEC-OBJECT-TYPE")
    {
        let long = t.attribute("LONG-NAME").unwrap_or_default();
        if let (Some(id), Some(kind)) = (t.attribute("IDENTIFIER"), Kind::of_type_name(long)) {
            types.insert(id, kind);
        }
        for a in child(t, "SPEC-ATTRIBUTES")
            .into_iter()
            .flat_map(|n| n.children())
        {
            if let (Some(id), Some(long)) = (a.attribute("IDENTIFIER"), a.attribute("LONG-NAME")) {
                attributes.insert(id, long.to_lowercase());
            }
        }
    }
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for (count, o) in child(content, "SPEC-OBJECTS")
        .into_iter()
        .flat_map(|n| n.children())
        .filter(|n| n.tag_name().name() == "SPEC-OBJECT")
        .enumerate()
    {
        if count >= MAX_REQIF_OBJECTS {
            return Err(ReqifError::TooManyObjects);
        }
        let identifier = o.attribute("IDENTIFIER").ok_or(ReqifError::NotReqif)?;
        if !seen.insert(identifier) {
            return Err(ReqifError::RepeatedIdentifier(identifier.to_owned()));
        }
        let Some(&kind) = reference(o, "TYPE").and_then(|t| types.get(t)) else {
            import.skipped += 1;
            continue;
        };
        let (mut name, mut text) = (String::new(), String::new());
        for value in child(o, "VALUES").into_iter().flat_map(|n| n.children()) {
            let Some(long) = reference(value, "DEFINITION").and_then(|d| attributes.get(d)) else {
                continue;
            };
            let found = match value.attribute("THE-VALUE") {
                Some(v) => v.to_owned(),
                None => match child(value, "THE-VALUE") {
                    Some(rich) => rich_text(rich),
                    None => continue,
                },
            };
            match long.as_str() {
                "reqif.name" | "name" | "title" | "reqif.chaptername" if name.is_empty() => {
                    name = found;
                }
                "reqif.text" | "text" | "description" if text.is_empty() => text = found,
                _ => {}
            }
        }
        let (text, text_cut) = fitted(&text, MAX_DESCRIPTION_CHARS);
        if name.trim().is_empty() {
            // A tool without titles: the first line of the text names it.
            name = text.lines().next().unwrap_or(identifier).to_owned();
        }
        let (name, name_cut) = fitted(&name.replace(['\n', '\t'], " "), MAX_NAME_CHARS);
        import.shortened += usize::from(text_cut) + usize::from(name_cut);
        out.push(Object {
            identifier,
            kind,
            name: if name.is_empty() {
                fitted(identifier, MAX_NAME_CHARS).0
            } else {
                name
            },
            text,
        });
    }
    Ok(out)
}

/// The element of `kind` that carries the `ID` written as `own`.
fn by_own_id(project: &Project, kind: Kind, own: &str) -> Option<ElementRef> {
    match kind {
        Kind::Goal => {
            let id: GoalId = own.parse().ok()?;
            project.cybersecurity_goal_idx(&id)?;
            Some(ElementRef::Goal(id))
        }
        Kind::Control => {
            let id: ControlId = own.parse().ok()?;
            project.security_control_idx(&id)?;
            Some(ElementRef::Control(id))
        }
        Kind::Claim => {
            let id: ClaimId = own.parse().ok()?;
            project.cybersecurity_claim_idx(&id)?;
            Some(ElementRef::Claim(id))
        }
        Kind::Requirement => {
            let id: ElementId = own.parse().ok()?;
            let found = project.element(id)?;
            (found.kind() == ElementKind::Requirement).then_some(ElementRef::Element(id))
        }
    }
}

/// A new element for `object`: the op that adds it and its reference. It keeps
/// the ID in an identifier this product wrote.
fn add(project: &Project, object: &Object<'_>, provenance: &Provenance) -> (Op, ElementRef) {
    let own = object.identifier.strip_prefix('_').unwrap_or_default();
    let name: Arc<str> = object.name.as_str().into();
    let provenance = provenance.clone();
    match object.kind {
        Kind::Goal => {
            let id = own.parse().unwrap_or_else(|_| GoalId::new_v7());
            (
                Op::AddCybersecurityGoal {
                    id,
                    name,
                    controls: Vec::new(),
                    provenance,
                },
                ElementRef::Goal(id),
            )
        }
        Kind::Control => {
            let id = own.parse().unwrap_or_else(|_| ControlId::new_v7());
            (
                Op::AddSecurityControl {
                    id,
                    name,
                    provenance,
                },
                ElementRef::Control(id),
            )
        }
        Kind::Claim => {
            let id = own.parse().unwrap_or_else(|_| ClaimId::new_v7());
            (
                Op::AddCybersecurityClaim {
                    id,
                    name,
                    provenance,
                },
                ElementRef::Claim(id),
            )
        }
        Kind::Requirement => {
            // Another kind of element may hold the ID.
            let id = own
                .parse()
                .ok()
                .filter(|&id| project.element(id).is_none())
                .unwrap_or_else(ElementId::new_v7);
            (
                Op::AddElement {
                    id,
                    kind: ElementKind::Requirement,
                    name,
                    provenance,
                },
                ElementRef::Element(id),
            )
        }
    }
}

fn rename(project: &Project, target: ElementRef, name: &str, p: &Provenance) -> Option<Op> {
    let current = match target {
        ElementRef::Goal(id) => project
            .cybersecurity_goal(project.cybersecurity_goal_idx(&id)?)?
            .name(),
        ElementRef::Control(id) => project
            .security_control(project.security_control_idx(&id)?)?
            .name(),
        ElementRef::Claim(id) => project
            .cybersecurity_claim(project.cybersecurity_claim_idx(&id)?)?
            .name(),
        ElementRef::Element(id) => project.element(id)?.name(),
        _ => return None,
    };
    if current == name {
        return None;
    }
    let (name, provenance) = (Arc::<str>::from(name), p.clone());
    Some(match target {
        ElementRef::Goal(id) => Op::RenameCybersecurityGoal {
            id,
            name,
            provenance,
        },
        ElementRef::Control(id) => Op::RenameSecurityControl {
            id,
            name,
            provenance,
        },
        ElementRef::Claim(id) => Op::RenameCybersecurityClaim {
            id,
            name,
            provenance,
        },
        ElementRef::Element(id) => Op::RenameElement {
            id,
            name,
            provenance,
        },
        _ => return None,
    })
}

/// The op that links two exchanged elements, in either direction; `None` when
/// the project has no link between their kinds.
fn link(a: ElementRef, b: ElementRef, p: &Provenance) -> Option<Op> {
    use ElementRef as E;
    let provenance = p.clone();
    Some(match (a, b) {
        (E::Element(id), E::Goal(g)) | (E::Goal(g), E::Element(id)) => Op::LinkElement {
            id,
            target: LinkTarget::Goal(g),
            provenance,
        },
        (E::Element(id), E::Control(c)) | (E::Control(c), E::Element(id)) => Op::LinkElement {
            id,
            target: LinkTarget::Control(c),
            provenance,
        },
        (E::Goal(goal), E::Control(control)) | (E::Control(control), E::Goal(goal)) => {
            Op::LinkGoalControl {
                goal,
                control,
                provenance,
            }
        }
        _ => return None,
    })
}

fn already_linked(project: &Project, op: &Op) -> bool {
    match op {
        Op::LinkElement { id, target, .. } => project
            .element(*id)
            .is_some_and(|e| e.links().contains(target)),
        Op::LinkGoalControl { goal, control, .. } => project
            .cybersecurity_goal_idx(goal)
            .and_then(|i| project.cybersecurity_goal(i))
            .zip(project.security_control_idx(control))
            .is_some_and(|(g, c)| g.controls().contains(&c)),
        _ => false,
    }
}

/// Reads a `ReqIF` document and works out the batch that brings it into
/// `project`. Objects are matched by their identifier; their type's name says
/// what they are. Time O(file + objects x log n), plus one copy of the
/// project to try the batch.
///
/// # Errors
///
/// A file over a limit, unreadable or not `ReqIF`, too many changes for one
/// edit, or a change the project refuses.
pub fn import_reqif(
    project: &Project,
    file: &str,
    actor: &str,
    now_ms: u64,
) -> Result<Import, ReqifError> {
    if file.len() > MAX_REQIF_BYTES {
        return Err(ReqifError::TooLarge);
    }
    let options = ParsingOptions {
        nodes_limit: MAX_REQIF_NODES,
        ..ParsingOptions::default()
    };
    let document = Document::parse_with_options(file, options)?;
    let root = document.root_element();
    if root.tag_name().name() != "REQ-IF" {
        return Err(ReqifError::NotReqif);
    }
    let content = child(root, "CORE-CONTENT")
        .and_then(|n| child(n, "REQ-IF-CONTENT"))
        .ok_or(ReqifError::NotReqif)?;
    let mut import = Import {
        ops: Vec::new(),
        added: 0,
        updated: 0,
        skipped: 0,
        shortened: 0,
    };
    let objects = read_objects(content, &mut import)?;
    let provenance = Provenance::import(actor, now_ms);

    // Elements that arrived with an identifier before.
    let known: HashMap<(Kind, &str), ElementRef> = project
        .all_external_refs()
        .flat_map(|(target, refs, _)| {
            let kind = match target {
                ElementRef::Goal(_) => Some(Kind::Goal),
                ElementRef::Control(_) => Some(Kind::Control),
                ElementRef::Claim(_) => Some(Kind::Claim),
                ElementRef::Element(id) => project
                    .element(id)
                    .is_some_and(|e| e.kind() == ElementKind::Requirement)
                    .then_some(Kind::Requirement),
                _ => None,
            };
            refs.iter()
                .filter(|r| r.system == ExternalSystem::ReqIf)
                .filter_map(move |r| Some(((kind?, &*r.key), target)))
        })
        .collect();

    let mut targets: HashMap<&str, ElementRef> = HashMap::new();
    for object in &objects {
        let existing = known
            .get(&(object.kind, object.identifier))
            .copied()
            .or_else(|| {
                let own = object.identifier.strip_prefix('_')?;
                by_own_id(project, object.kind, own)
            });
        let target = if let Some(target) = existing {
            let before = import.ops.len();
            import
                .ops
                .extend(rename(project, target, &object.name, &provenance));
            if !object.text.is_empty() && project.description(target) != Some(&object.text) {
                import.ops.push(Op::SetDescription {
                    target,
                    text: object.text.as_str().into(),
                    provenance: provenance.clone(),
                });
            }
            import.updated += usize::from(import.ops.len() > before);
            target
        } else {
            let (op, target) = add(project, object, &provenance);
            import.ops.push(op);
            import.added += 1;
            if !object.text.is_empty() {
                import.ops.push(Op::SetDescription {
                    target,
                    text: object.text.as_str().into(),
                    provenance: provenance.clone(),
                });
            }
            // A foreign identifier is kept, to match it next time and to
            // write it back.
            let own = format!("_{}", own_id(target));
            let key = object.identifier;
            if own != key && key.chars().count() <= MAX_EXTERNAL_KEY_CHARS {
                import.ops.push(Op::SetExternalRefs {
                    target,
                    refs: [ExternalRef {
                        system: ExternalSystem::ReqIf,
                        key: key.into(),
                        title: "".into(),
                        url: "".into(),
                        synced_ms: Some(now_ms),
                    }]
                    .into(),
                    provenance: provenance.clone(),
                });
            }
            target
        };
        targets.insert(object.identifier, target);
    }

    let mut linked = HashSet::new();
    for r in child(content, "SPEC-RELATIONS")
        .into_iter()
        .flat_map(|n| n.children())
        .filter(|n| n.tag_name().name() == "SPEC-RELATION")
    {
        let end = |wrapper| reference(r, wrapper).and_then(|id| targets.get(id).copied());
        let op = end("SOURCE")
            .zip(end("TARGET"))
            .and_then(|(a, b)| Some(((a.min(b), a.max(b)), link(a, b, &provenance)?)));
        match op {
            Some((pair, op)) => {
                if !already_linked(project, &op) && linked.insert(pair) {
                    import.ops.push(op);
                }
            }
            None => import.skipped += 1,
        }
    }

    if import.ops.len() > MAX_SUBMIT_OPS {
        return Err(ReqifError::TooManyChanges(import.ops.len()));
    }
    let mut trial = project.clone();
    for op in &import.ops {
        trial.apply(op.clone())?;
    }
    Ok(import)
}

/// The ID of an exchanged element as text.
fn own_id(target: ElementRef) -> String {
    match target {
        ElementRef::Goal(id) => id.to_string(),
        ElementRef::Control(id) => id.to_string(),
        ElementRef::Claim(id) => id.to_string(),
        ElementRef::Element(id) => id.to_string(),
        _ => String::new(),
    }
}
