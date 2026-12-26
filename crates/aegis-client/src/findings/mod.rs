//! Findings of a security test as evidence in the project (ADR 0080).
//!
//! A tester's file becomes verification records: one per finding, linked to
//! the threat scenarios, controls and requirements it is about, with the
//! tester's identifier as an external reference. The file of a later retest
//! finds the same records by that identifier and changes their result, so
//! the project says for each finding whether it is still there.
//!
//! Nothing is guessed in the project's favour: a finding the file does not
//! name keeps its result, and a status we do not know is not "fixed".

mod read;

use std::collections::{BTreeMap, BTreeSet};

use aegis_model::{
    AttrValue, Element, ElementId, ElementKind, ElementRef, ExternalRef, ExternalSystem,
    LinkTarget, MAX_DESCRIPTION_CHARS, MAX_ELEMENT_LINKS, MAX_EXTERNAL_TITLE_CHARS, Op, Project,
    Provenance, RESULT_FAILED, RESULT_OPEN, RESULT_PASSED, Vocabulary,
};

pub use read::{
    Finding, FindingStatus, FindingsError, FindingsFile, MAX_FINDINGS, MAX_FINDINGS_BYTES,
    read_findings,
};

use crate::commands::Edit;
use crate::i18n::Catalog;
use crate::table::Tone;
use crate::workspace::MAX_SUBMIT_OPS;

impl FindingStatus {
    /// The result stored on the verification record.
    #[must_use]
    pub const fn result(self) -> &'static str {
        match self {
            Self::StillThere => RESULT_FAILED,
            Self::Unclear => RESULT_OPEN,
            Self::Fixed => RESULT_PASSED,
        }
    }

    /// The colour it is shown in.
    #[must_use]
    pub const fn tone(self) -> Tone {
        match self {
            Self::StillThere => Tone::High,
            Self::Unclear => Tone::Medium,
            Self::Fixed => Tone::VeryLow,
        }
    }

    /// The message that names it.
    #[must_use]
    pub const fn label_id(self) -> &'static str {
        match self {
            Self::StillThere => "findings-still-there",
            Self::Unclear => "findings-unclear",
            Self::Fixed => "findings-fixed",
        }
    }
}

/// One verification record made or changed by an import
/// ([`Edit::RecordFindings`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FindingRecord {
    /// The verification record.
    pub id: ElementId,
    /// The name, method and reference of a new record; `None` for one the
    /// project has.
    pub new: Option<NewRecord>,
    /// The result key.
    pub result: &'static str,
    /// Links to add (`true`) and to remove (`false`).
    pub links: Vec<(LinkTarget, bool)>,
    /// The whole description.
    pub description: String,
}

/// What only a new record gets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewRecord {
    /// The finding's title.
    pub name: String,
    /// The verification method: a key of the pack, or free text.
    pub method: Option<String>,
    /// The finding in the tester's file.
    pub reference: ExternalRef,
}

/// The ops of an import, all with the source "import".
pub(crate) fn record_ops(
    project: &Project,
    records: &[FindingRecord],
    actor: &str,
    now_ms: u64,
) -> Vec<Op> {
    let provenance = Provenance::import(actor, now_ms);
    let value = |list: Vocabulary, text: &str| {
        let declared = project
            .methodology()
            .vocabulary(list)
            .iter()
            .any(|e| &*e.key == text);
        Some(if declared {
            AttrValue::Choice(text.into())
        } else {
            AttrValue::Text(text.into())
        })
    };
    let mut ops = Vec::new();
    for r in records {
        let id = r.id;
        let set = |key: &str, value: Option<AttrValue>| Op::SetElementAttribute {
            id,
            key: key.into(),
            value,
            provenance: provenance.clone(),
        };
        if let Some(new) = &r.new {
            ops.push(Op::AddElement {
                id,
                kind: ElementKind::Verification,
                name: new.name.as_str().into(),
                provenance: provenance.clone(),
            });
            if let Some(method) = &new.method {
                ops.push(set("method", value(Vocabulary::VerificationMethod, method)));
            }
            ops.push(Op::SetExternalRefs {
                target: ElementRef::Element(id),
                refs: [new.reference.clone()].into(),
                provenance: provenance.clone(),
            });
        }
        ops.push(set(
            "result",
            value(Vocabulary::VerificationResult, r.result),
        ));
        for &(target, linked) in &r.links {
            let provenance = provenance.clone();
            ops.push(if linked {
                Op::LinkElement {
                    id,
                    target,
                    provenance,
                }
            } else {
                Op::UnlinkElement {
                    id,
                    target,
                    provenance,
                }
            });
        }
        ops.push(Op::SetDescription {
            target: ElementRef::Element(id),
            text: r.description.as_str().into(),
            provenance: provenance.clone(),
        });
    }
    ops
}

/// What an import does with one finding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// The project does not have it yet.
    New,
    /// The project has it as `visual_id`; `before` is the result it has now.
    Update {
        /// The record's short ID, for example `VR03`.
        visual_id: String,
        /// The status its result says now; `None` when it has none.
        before: Option<FindingStatus>,
        /// The record's name when it is not the finding's title. Testers who
        /// number their findings 1, 2, 3 all have a finding 1, so the user
        /// checks that both are the same.
        other_title: Option<String>,
    },
    /// This file was already imported into `visual_id`.
    Known {
        /// The record's short ID.
        visual_id: String,
    },
}

/// One finding on the screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FindingRow {
    /// What the import does with it.
    pub change: Change,
    /// Whether the import takes it.
    pub taken: bool,
    /// What it is about, by the user's choice, else by the record's links and
    /// the project IDs in the file.
    pub targets: BTreeSet<LinkTarget>,
    record: Option<ElementId>,
    /// The most links the import adds and removes for it.
    links_max: usize,
}

/// The state of the import screen: the file, and what would change in the
/// project. The window only draws it.
#[derive(Clone, Debug)]
pub struct FindingsScreen {
    file: FindingsFile,
    rows: Vec<FindingRow>,
    left: BTreeSet<usize>,
    targets: BTreeMap<usize, BTreeSet<LinkTarget>>,
    missing: Vec<String>,
}

impl FindingsScreen {
    /// The screen for `file` over `project`.
    #[must_use]
    pub fn new(file: FindingsFile, project: &Project) -> Self {
        let mut screen = Self {
            file,
            rows: Vec::new(),
            left: BTreeSet::new(),
            targets: BTreeMap::new(),
            missing: Vec::new(),
        };
        screen.refresh(project);
        screen
    }

    /// Compares the file with `project` again, keeping the user's choices.
    /// Time O(project + findings x their text).
    pub fn refresh(&mut self, project: &Project) {
        let records: BTreeMap<String, ElementId> = finding_records(project).collect();
        let ids = project_ids(project);
        let rows = self.file.findings.iter().enumerate().map(|(ix, f)| {
            let record = records.get(f.id.as_str()).copied();
            let element = record.and_then(|id| project.element(id));
            let targets = match (self.targets.get(&ix), element) {
                (Some(chosen), _) => chosen
                    .iter()
                    .copied()
                    .filter(|t| target_label(project, *t).is_some())
                    .collect(),
                (None, Some(e)) if !e.links().is_empty() => e.links().iter().copied().collect(),
                _ => mentioned(f, &ids),
            };
            let change = match record {
                None => Change::New,
                Some(id) => {
                    let visual_id = project.element_visual_id(id).unwrap_or_default();
                    let known = project
                        .description(ElementRef::Element(id))
                        .is_some_and(|d| d.contains(&self.file.sha256));
                    if known && !self.targets.contains_key(&ix) {
                        Change::Known { visual_id }
                    } else {
                        Change::Update {
                            visual_id,
                            before: status_of(project, id),
                            other_title: element
                                .map(Element::name)
                                .filter(|name| *name != f.title)
                                .map(str::to_owned),
                        }
                    }
                }
            };
            FindingRow {
                links_max: targets.len() + element.map_or(0, |e| e.links().len()),
                taken: !self.left.contains(&ix) && !matches!(change, Change::Known { .. }),
                change,
                targets,
                record,
            }
        });
        self.rows = rows.collect();
        let named: BTreeSet<&str> = self.file.findings.iter().map(|f| f.id.as_str()).collect();
        self.missing = records
            .iter()
            .filter(|(key, id)| {
                !named.contains(key.as_str())
                    && status_of(project, **id) != Some(FindingStatus::Fixed)
            })
            .filter_map(|(_, id)| project.element_visual_id(*id))
            .collect();
    }

    /// The file read.
    #[must_use]
    pub fn file(&self) -> &FindingsFile {
        &self.file
    }

    /// Each finding with what the import does with it, in file order.
    pub fn rows(&self) -> impl ExactSizeIterator<Item = (&Finding, &FindingRow)> {
        self.file.findings.iter().zip(&self.rows)
    }

    /// The records of earlier tests this file does not name and that are not
    /// fixed. They keep their result.
    #[must_use]
    pub fn missing(&self) -> &[String] {
        &self.missing
    }

    /// Takes finding `ix` into the import, or leaves it out.
    pub fn set_taken(&mut self, ix: usize, taken: bool, project: &Project) {
        if taken {
            self.left.remove(&ix);
        } else {
            self.left.insert(ix);
        }
        self.refresh(project);
    }

    /// Says whether finding `ix` is about `target`.
    pub fn set_target(&mut self, ix: usize, target: LinkTarget, on: bool, project: &Project) {
        let Some(row) = self.rows.get(ix) else {
            return;
        };
        let mut targets = row.targets.clone();
        if on && targets.len() < MAX_ELEMENT_LINKS {
            targets.insert(target);
        } else if !on {
            targets.remove(&target);
        }
        self.targets.insert(ix, targets);
        self.refresh(project);
    }

    /// How many findings the user takes.
    #[must_use]
    pub fn count(&self) -> usize {
        self.rows.iter().filter(|r| r.taken).count()
    }

    /// How many of them [`edit`](Self::edit) imports: one edit has room for
    /// about 170. The rest stay on the screen for the next one.
    #[must_use]
    pub fn count_now(&self) -> usize {
        let mut ops = 0;
        self.rows
            .iter()
            .filter(|r| r.taken)
            .take_while(|r| {
                // At most: add, method, reference, result, description, and
                // a link added or removed for each target.
                ops += 5 + r.links_max;
                ops <= MAX_SUBMIT_OPS
            })
            .count()
    }

    /// How many taken findings are linked to nothing.
    #[must_use]
    pub fn unlinked(&self) -> usize {
        let open = |r: &&FindingRow| r.taken && r.targets.is_empty();
        self.rows.iter().filter(open).count()
    }

    /// The import as one edit; `None` when nothing is taken. The records'
    /// texts are in the language of `words`.
    #[must_use]
    pub fn edit(&self, project: &Project, words: &Catalog, now_ms: u64) -> Option<Edit> {
        let taken = self
            .rows()
            .filter(|(_, row)| row.taken)
            .take(self.count_now());
        let records: Vec<_> = taken
            .map(|(f, row)| self.record(project, words, now_ms, f, row))
            .collect();
        (!records.is_empty()).then_some(Edit::RecordFindings(records))
    }

    fn record(
        &self,
        project: &Project,
        words: &Catalog,
        now_ms: u64,
        f: &Finding,
        row: &FindingRow,
    ) -> FindingRecord {
        let have: BTreeSet<LinkTarget> = row
            .record
            .and_then(|id| project.element(id))
            .map(|e| e.links().iter().copied().collect())
            .unwrap_or_default();
        let added = row.targets.difference(&have).map(|t| (*t, true));
        let removed = have.difference(&row.targets).map(|t| (*t, false));
        let history = words.tr_with(
            "findings-history",
            &[
                ("date", &crate::time::date_ms(now_ms)),
                ("status", &words.tr(f.status.label_id())),
                ("file", &self.file.name),
                ("hash", &self.file.sha256),
            ],
        );
        let (id, new, before) = match row.record {
            Some(id) => {
                let text = project.description(ElementRef::Element(id));
                (id, None, text.unwrap_or_default().to_owned())
            }
            None => (
                ElementId::new_v7(),
                Some(NewRecord {
                    name: f.title.clone(),
                    method: method(project, words),
                    reference: ExternalRef {
                        system: ExternalSystem::Finding,
                        key: f.id.as_str().into(),
                        title: read::cut(&f.title, MAX_EXTERNAL_TITLE_CHARS).into(),
                        url: f.url.as_str().into(),
                        synced_ms: Some(now_ms),
                    },
                }),
                body(f, words),
            ),
        };
        FindingRecord {
            id,
            new,
            result: f.status.result(),
            links: added.chain(removed).collect(),
            description: with_history(&before, &history),
        }
    }
}

/// `text` with one more line of history at its end. When that is too long
/// the text before the history gives way, never the history.
fn with_history(text: &str, line: &str) -> String {
    let (body, history) = match text.rsplit_once("\n\n") {
        Some((body, history)) if history.starts_with("• ") => (body, format!("{history}\n")),
        _ => (text, String::new()),
    };
    let history = format!("{history}• {line}");
    let room = MAX_DESCRIPTION_CHARS.saturating_sub(history.chars().count() + 2);
    if body.trim().is_empty() || room == 0 {
        return read::cut(&history, MAX_DESCRIPTION_CHARS);
    }
    format!("{}\n\n{history}", read::cut(body, room))
}

/// The tester's words about a new finding, one labelled line each.
fn body(f: &Finding, words: &Catalog) -> String {
    let labelled = [
        ("findings-severity", &f.severity),
        ("findings-place", &f.place),
        ("findings-weakness", &f.weakness),
        ("findings-evidence", &f.evidence),
    ];
    let mut out: Vec<String> = labelled
        .into_iter()
        .filter(|(_, text)| !text.is_empty())
        .map(|(id, text)| format!("{}: {text}", words.tr(id)))
        .collect();
    if !f.details.is_empty() {
        out.push(format!("\n{}", f.details));
    }
    if !f.advice.is_empty() {
        out.push(format!("\n{}: {}", words.tr("findings-advice"), f.advice));
    }
    out.join("\n").trim().to_owned()
}

/// The pack's method for a penetration test, else for a test; free text when
/// the pack leaves the methods open, and nothing when its list has neither.
fn method(project: &Project, words: &Catalog) -> Option<String> {
    let declared = project
        .methodology()
        .vocabulary(Vocabulary::VerificationMethod);
    if declared.is_empty() {
        return Some(words.tr("findings-method"));
    }
    ["penetration-test", "test"]
        .into_iter()
        .find(|key| declared.iter().any(|e| &*e.key == *key))
        .map(str::to_owned)
}

/// The verification records made from findings, by the tester's identifier.
fn finding_records(project: &Project) -> impl Iterator<Item = (String, ElementId)> + '_ {
    project
        .elements(ElementKind::Verification)
        .flat_map(|(id, _)| {
            project
                .external_refs(ElementRef::Element(id))
                .iter()
                .filter(|r| r.system == ExternalSystem::Finding)
                .map(move |r| (r.key.to_string(), id))
        })
}

/// What the result of a verification says; `None` for no result, or one that
/// is not of ours.
#[must_use]
pub fn status_of(project: &Project, verification: ElementId) -> Option<FindingStatus> {
    let (AttrValue::Text(v) | AttrValue::Choice(v) | AttrValue::Level(v)) =
        project.element(verification)?.attribute("result")?
    else {
        return None;
    };
    [
        FindingStatus::StillThere,
        FindingStatus::Unclear,
        FindingStatus::Fixed,
    ]
    .into_iter()
    .find(|s| v.eq_ignore_ascii_case(s.result()))
}

/// The label of a stored verification result: the pack's word for it, else
/// ours for the results an import writes, else the text itself.
#[must_use]
pub fn result_label(project: &Project, result: &str, words: &Catalog) -> String {
    let lang = words.language().code();
    let pack = project
        .methodology()
        .vocabulary_label(Vocabulary::VerificationResult, result, lang);
    match (pack, result) {
        (Some(label), _) => label.to_owned(),
        (None, RESULT_FAILED) => words.tr("verification-failed"),
        (None, RESULT_PASSED) => words.tr("verification-passed"),
        (None, RESULT_OPEN) => words.tr("verification-open"),
        (None, other) => other.to_owned(),
    }
}

/// Everything a finding can be about, by its short ID in lower case.
fn project_ids(project: &Project) -> BTreeMap<String, LinkTarget> {
    choices(project)
        .into_iter()
        .filter_map(|t| Some((target_id(project, t)?.to_lowercase(), t)))
        .collect()
}

/// The threat scenarios, controls and requirements of `project`, in that
/// order: what a finding can be about.
#[must_use]
pub fn choices(project: &Project) -> Vec<LinkTarget> {
    let threats = project.threat_scenarios();
    let controls = project.security_controls();
    let requirements = project.elements(ElementKind::Requirement);
    threats
        .map(|(_, id, _)| LinkTarget::Threat(id))
        .chain(controls.map(|(_, id, _)| LinkTarget::Control(id)))
        .chain(requirements.map(|(id, _)| LinkTarget::Requirement(id)))
        .collect()
}

fn target_id(project: &Project, target: LinkTarget) -> Option<String> {
    project.visual_id(match target {
        LinkTarget::Threat(id) => ElementRef::Threat(id),
        LinkTarget::Control(id) => ElementRef::Control(id),
        LinkTarget::Requirement(id) => ElementRef::Element(id),
        _ => return None,
    })
}

/// `T03 · Replay the unlock command`; `None` when the project does not have
/// it (any more).
#[must_use]
pub fn target_label(project: &Project, target: LinkTarget) -> Option<String> {
    let name = match target {
        LinkTarget::Threat(id) => project
            .threat_scenario(project.threat_scenario_idx(&id)?)?
            .name(),
        LinkTarget::Control(id) => project
            .security_control(project.security_control_idx(&id)?)?
            .name(),
        LinkTarget::Requirement(id) => project.element(id)?.name(),
        _ => return None,
    };
    Some(format!("{} · {name}", target_id(project, target)?))
}

/// What the tester names by its project ID: in the column for it, or else
/// in the title, the place or the details.
fn mentioned(f: &Finding, ids: &BTreeMap<String, LinkTarget>) -> BTreeSet<LinkTarget> {
    let find = |text: &str| -> BTreeSet<LinkTarget> {
        text.split(|c: char| !c.is_ascii_alphanumeric())
            .filter_map(|word| ids.get(&word.to_lowercase()).copied())
            .take(MAX_ELEMENT_LINKS)
            .collect()
    };
    let named = find(&f.project_ids);
    if !named.is_empty() {
        return named;
    }
    find(&format!("{} {} {}", f.title, f.place, f.details))
}

/// The last line of history an import wrote on `verification`: the date, the
/// status, the file and its checksum.
#[must_use]
pub fn last_evidence(project: &Project, verification: ElementId) -> Option<&str> {
    project
        .description(ElementRef::Element(verification))?
        .lines()
        .next_back()?
        .strip_prefix("• ")
}

/// A verification of a threat, control or requirement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkedTest {
    /// Its short ID and name: `VR03 · Replay works`.
    pub label: String,
    /// The result in words; empty when it has none.
    pub result: String,
    /// What the result says, when it is one of the three we know.
    pub status: Option<FindingStatus>,
}

/// The verifications about `target`, in the order of the project.
#[must_use]
pub fn tests_of(project: &Project, target: LinkTarget, words: &Catalog) -> Vec<LinkedTest> {
    project
        .elements(ElementKind::Verification)
        .filter(|(_, e)| e.links().binary_search(&target).is_ok())
        .map(|(id, e)| LinkedTest {
            label: format!(
                "{} · {}",
                project.element_visual_id(id).unwrap_or_default(),
                e.name()
            ),
            result: match e.attribute("result") {
                Some(AttrValue::Text(v) | AttrValue::Choice(v) | AttrValue::Level(v)) => {
                    result_label(project, v, words)
                }
                _ => String::new(),
            },
            status: status_of(project, id),
        })
        .collect()
}
