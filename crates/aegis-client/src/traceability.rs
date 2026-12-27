//! Traceability from damage scenario to control (TRC-04): one row per threat
//! scenario, and how much of each link is covered.

use crate::relations::{self, RelationKey};
use crate::view::Selection;
use crate::workspace::Workspace;
use crate::{pages, table};

/// One threat scenario with everything it traces to, each cell a list of
/// visual IDs (empty when nothing is linked).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TraceRow {
    /// The threat scenario, to open it.
    pub target: Selection,
    /// The threat as `visual id · name`.
    pub threat: String,
    /// Damage scenarios it leads to.
    pub damages: String,
    /// Its attack tree.
    pub tree: String,
    /// Cybersecurity goals.
    pub goals: String,
    /// Requirements refining those goals, each once.
    pub requirements: String,
    /// Cybersecurity claim.
    pub claim: String,
    /// Controls of its goals, each once.
    pub controls: String,
}

/// How many elements of one kind have a link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Coverage {
    /// Message ID naming the link.
    pub label: &'static str,
    /// Elements that have it.
    pub covered: usize,
    /// All elements counted.
    pub total: usize,
}

/// The matrix and its coverage numbers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Traceability {
    /// One row per shown threat scenario, in project order.
    pub rows: Vec<TraceRow>,
    /// Threats with a damage scenario, a tree, and a goal or claim; damage
    /// scenarios with a threat; goals with a control.
    pub coverage: [Coverage; 5],
}

/// Builds the matrix of the elements `shows` accepts.
/// Time O((threats + damage scenarios + goals) x links).
#[must_use]
pub fn traceability(ws: &Workspace, shows: &dyn Fn(Selection) -> bool) -> Traceability {
    let project = ws.project();
    let ids = |links: &[Selection]| {
        links
            .iter()
            .map(|&s| pages::selection_visual_id(project, s))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let linked = |key, from| {
        let mut links = relations::related(project, key, from);
        links.retain(|&s| shows(s));
        links
    };
    let count = |label, flags: Vec<bool>| Coverage {
        label,
        covered: flags.iter().filter(|&&f| f).count(),
        total: flags.len(),
    };

    let (mut rows, mut with_damage, mut with_tree, mut answered) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (_, id, _) in project.threat_scenarios() {
        let threat = Selection::Threat(id);
        if !shows(threat) {
            continue;
        }
        let damages = linked(RelationKey::THREAT_DAMAGES, threat);
        let tree = linked(RelationKey::THREAT_TREE, threat);
        let goals = linked(RelationKey::THREAT_GOAL, threat);
        let claim = linked(RelationKey::THREAT_CLAIM, threat);
        let mut controls = Vec::new();
        for &goal in &goals {
            for control in linked(RelationKey::GOAL_CONTROLS, goal) {
                if !controls.contains(&control) {
                    controls.push(control);
                }
            }
        }
        let requirements: Vec<String> = project
            .elements(aegis_model::ElementKind::Requirement)
            .filter(|(_, r)| {
                goals.iter().any(|&g| {
                    matches!(g, Selection::Goal(id)
                        if r.links().contains(&aegis_model::LinkTarget::Goal(id)))
                })
            })
            .filter_map(|(id, _)| project.element_visual_id(id))
            .collect();
        with_damage.push(!damages.is_empty());
        with_tree.push(!tree.is_empty());
        answered.push(!goals.is_empty() || !claim.is_empty());
        rows.push(TraceRow {
            target: threat,
            threat: format!(
                "{} · {}",
                pages::selection_visual_id(project, threat),
                table::selection_label(project, threat)
            ),
            damages: ids(&damages),
            tree: ids(&tree),
            goals: ids(&goals),
            requirements: requirements.join(", "),
            claim: ids(&claim),
            controls: ids(&controls),
        });
    }
    let used_damages = project
        .damage_scenarios()
        .map(|(_, id, _)| Selection::Damage(id))
        .filter(|&s| shows(s))
        .map(|s| {
            relations::reverse_related(project, RelationKey::THREAT_DAMAGES, s)
                .into_iter()
                .any(shows)
        })
        .collect();
    let controlled_goals = project
        .cybersecurity_goals()
        .map(|(_, id, _)| Selection::Goal(id))
        .filter(|&s| shows(s))
        .map(|s| !linked(RelationKey::GOAL_CONTROLS, s).is_empty())
        .collect();
    Traceability {
        rows,
        coverage: [
            count("trace-threats-damage", with_damage),
            count("trace-threats-tree", with_tree),
            count("trace-threats-answered", answered),
            count("trace-damage-threat", used_damages),
            count("trace-goals-control", controlled_goals),
        ],
    }
}

/// Every requirement (TRC-03) with its goals, controls, allocation and
/// verifications. With `all` false, only those linked to something `shows`
/// accepts. Time O(requirements x (links + verifications)).
#[must_use]
pub fn requirement_rows(
    ws: &Workspace,
    all: bool,
    shows: &dyn Fn(Selection) -> bool,
    catalog: &crate::i18n::Catalog,
    lang: crate::i18n::Language,
) -> Vec<Vec<String>> {
    use aegis_model::{AttrValue, ElementKind, ElementRef, LinkTarget, Vocabulary};
    let project = ws.project();
    let text = |value: Option<&AttrValue>| match value {
        Some(AttrValue::Text(v) | AttrValue::Choice(v) | AttrValue::Level(v)) => v.to_string(),
        _ => String::new(),
    };
    project
        .elements(ElementKind::Requirement)
        .filter_map(|(id, requirement)| {
            let (mut goals, mut controls, mut allocated) = (Vec::new(), Vec::new(), Vec::new());
            if text(requirement.attribute("allocated-item")) == "yes" {
                allocated.push(catalog.tr("allocated-item"));
            }
            let mut linked = false;
            for &link in requirement.links() {
                let (list, selection) = match link {
                    LinkTarget::Goal(g) => (&mut goals, Selection::Goal(g)),
                    LinkTarget::Control(c) => (&mut controls, Selection::Control(c)),
                    LinkTarget::Component(c) => (&mut allocated, Selection::Component(c)),
                    _ => continue,
                };
                if shows(selection) {
                    linked = true;
                    list.push(pages::selection_visual_id(project, selection));
                }
            }
            if !all && !linked {
                return None;
            }
            let verifications: Vec<String> = project
                .elements(ElementKind::Verification)
                .filter(|(_, v)| v.links().contains(&LinkTarget::Requirement(id)))
                .map(|(v_id, v)| {
                    let detail: Vec<String> = [
                        ("method", Vocabulary::VerificationMethod),
                        ("result", Vocabulary::VerificationResult),
                    ]
                    .iter()
                    .map(|&(key, list)| {
                        let value = text(v.attribute(key));
                        if key == "result" {
                            return crate::findings::result_label(project, &value, catalog);
                        }
                        project
                            .methodology()
                            .vocabulary_label(list, &value, lang.code())
                            .map_or(value, str::to_owned)
                    })
                    .filter(|t| !t.is_empty())
                    .collect();
                    let mut out = format!(
                        "{} {}",
                        project.element_visual_id(v_id).unwrap_or_default(),
                        v.name()
                    );
                    if !detail.is_empty() {
                        out = format!("{out} ({})", detail.join(", "));
                    }
                    out
                })
                .collect();
            Some(vec![
                format!(
                    "{} · {}",
                    project.element_visual_id(id).unwrap_or_default(),
                    requirement.name()
                ),
                crate::report::doc::description_of(ws, ElementRef::Element(id), lang)
                    .map(|text| crate::report::markdown::plain(&text))
                    .unwrap_or_default(),
                goals.join(", "),
                controls.join(", "),
                allocated.join(", "),
                verifications.join("; "),
            ])
        })
        .collect()
}

/// The headers of [`requirement_rows`].
#[must_use]
pub fn requirement_headers(
    names: &aegis_model::ElementNamesDef,
    catalog: &crate::i18n::Catalog,
) -> Vec<String> {
    vec![
        catalog.tr("requirement"),
        catalog.tr("term-description"),
        names.cybersecurity_goal.plural.to_string(),
        names.security_control.plural.to_string(),
        catalog.tr("allocated-to"),
        catalog.tr("verifications"),
    ]
}

/// Every verification that a security test made, or that is about a threat
/// scenario or a control: its result, what it is about, the tester's
/// identifier and the evidence of the last import. With `all` false, only
/// those about something `shows` accepts. Time O(verifications x links).
#[must_use]
pub fn security_test_rows(
    ws: &Workspace,
    all: bool,
    shows: &dyn Fn(Selection) -> bool,
    catalog: &crate::i18n::Catalog,
) -> Vec<Vec<String>> {
    use aegis_model::{AttrValue, ElementKind, ElementRef, ExternalSystem, LinkTarget};
    let project = ws.project();
    project
        .elements(ElementKind::Verification)
        .filter_map(|(id, test)| {
            let tester: Vec<&str> = project
                .external_refs(ElementRef::Element(id))
                .iter()
                .filter(|r| r.system == ExternalSystem::Finding)
                .map(|r| &*r.key)
                .collect();
            let selection = |link: &LinkTarget| match *link {
                LinkTarget::Threat(t) => Some(Selection::Threat(t)),
                LinkTarget::Control(c) => Some(Selection::Control(c)),
                _ => None,
            };
            let about: Vec<Selection> = test.links().iter().filter_map(selection).collect();
            let shown = all || about.iter().any(|s| shows(*s));
            if (tester.is_empty() && about.is_empty()) || !shown {
                return None;
            }
            let about: Vec<String> = test
                .links()
                .iter()
                .filter_map(|link| crate::findings::target_label(project, *link))
                .filter_map(|label| label.split(' ').next().map(str::to_owned))
                .collect();
            let result = match test.attribute("result") {
                Some(AttrValue::Text(v) | AttrValue::Choice(v) | AttrValue::Level(v)) => {
                    crate::findings::result_label(project, v, catalog)
                }
                _ => String::new(),
            };
            let visual_id = project.element_visual_id(id).unwrap_or_default();
            Some(vec![
                format!("{visual_id} · {}", test.name()),
                result,
                about.join(", "),
                tester.join(", "),
                crate::findings::last_evidence(project, id)
                    .unwrap_or_default()
                    .to_owned(),
            ])
        })
        .collect()
}

/// The headers of [`security_test_rows`].
#[must_use]
pub fn security_test_headers(catalog: &crate::i18n::Catalog) -> Vec<String> {
    [
        "verifications",
        "trace-verification-result",
        "findings-about",
        "external-finding-id",
        "findings-evidence",
    ]
    .map(|id| catalog.tr(id))
    .to_vec()
}

/// `visual id · name` of what `target` names, or `None` when the view does
/// not show it. The project and the item texts are always shown; a
/// requirement or other generic element when `all` is true or it links
/// something shown.
pub(crate) fn element_label(
    project: &aegis_model::Project,
    target: aegis_model::ElementRef,
    all: bool,
    shows: &dyn Fn(Selection) -> bool,
    words: &crate::i18n::Catalog,
) -> Option<String> {
    use aegis_model::{ElementRef, LinkTarget, Reason};
    Some(
        match crate::inspector::reason_target(Reason::OwnerExcluded(target)) {
            Some(s) if !shows(s) => return None,
            Some(s) => format!(
                "{} · {}",
                pages::selection_visual_id(project, s),
                table::selection_label(project, s)
            ),
            None => match target {
                ElementRef::Element(id) => {
                    let e = project.element(id)?;
                    let linked = e.links().iter().any(|&link| match link {
                        LinkTarget::Goal(g) => shows(Selection::Goal(g)),
                        LinkTarget::Control(c) => shows(Selection::Control(c)),
                        LinkTarget::Component(c) => shows(Selection::Component(c)),
                        LinkTarget::Threat(t) => shows(Selection::Threat(t)),
                        _ => false,
                    });
                    if !all && !linked {
                        return None;
                    }
                    format!(
                        "{} · {}",
                        project.element_visual_id(id).unwrap_or_default(),
                        e.name()
                    )
                }
                ElementRef::ItemDescription => words.tr("item-description"),
                ElementRef::ItemScope => words.tr("item-scope"),
                _ => words.tr("review-target-project"),
            },
        },
    )
}

/// Human-readable `visual id · name` label for a live [`aegis_model::ElementRef`]
/// owner, or `None` when the owner does not exist in `project`. Time O(log n).
#[must_use]
pub fn trace_target_label(
    project: &aegis_model::Project,
    target: aegis_model::ElementRef,
    catalog: &crate::i18n::Catalog,
) -> Option<String> {
    use aegis_model::{ElementRef, Reason};
    if let ElementRef::SharedStep(id) = target {
        let idx = project.shared_step_idx(&id)?;
        return Some(format!(
            "{} · {}",
            project.shared_step_visual_id(idx).unwrap_or_default(),
            project.shared_step(idx)?.name()
        ));
    }
    match crate::inspector::reason_target(Reason::OwnerExcluded(target)) {
        Some(s) if selection_exists(project, s) => Some(format!(
            "{} · {}",
            pages::selection_visual_id(project, s),
            table::selection_label(project, s)
        )),
        Some(_) => None,
        None => match target {
            ElementRef::Element(id) => Some(format!(
                "{} · {}",
                project.element_visual_id(id).unwrap_or_default(),
                project.element(id)?.name()
            )),
            ElementRef::ItemDescription => Some(catalog.tr("item-description")),
            ElementRef::ItemScope => Some(catalog.tr("item-scope")),
            ElementRef::Project => Some(catalog.tr("review-target-project")),
            _ => None,
        },
    }
}

/// Whether `sel` currently exists in `project`. Time O(1).
#[must_use]
pub fn selection_exists(project: &aegis_model::Project, sel: Selection) -> bool {
    use Selection as S;
    match sel {
        S::Component(id) => project.component_idx(&id).is_some(),
        S::Interface(id) => project.interface_idx(&id).is_some(),
        S::DataFlow(id) => project.data_flow_idx(&id).is_some(),
        S::TrustBoundary(id) => project.trust_boundary_idx(&id).is_some(),
        S::Asset(id) => project.asset_idx(&id).is_some(),
        S::Damage(id) => project.damage_scenario_idx(&id).is_some(),
        S::Threat(id) => project.threat_scenario_idx(&id).is_some(),
        S::Tree(id) => project.attack_tree_idx(&id).is_some(),
        S::TreeNode(tree, node) => project
            .attack_tree_idx(&tree)
            .and_then(|i| project.attack_tree(i))
            .and_then(|t| t.idx_of(&node))
            .is_some(),
        S::Control(id) => project.security_control_idx(&id).is_some(),
        S::Goal(id) => project.cybersecurity_goal_idx(&id).is_some(),
        S::Claim(id) => project.cybersecurity_claim_idx(&id).is_some(),
        S::SharedStep(id) => project.shared_step_idx(&id).is_some(),
        S::Party(id) => project.party_idx(&id).is_some(),
        S::Condition(id) => project.condition_idx(&id).is_some(),
        S::Assumption(id) => project.assumption_idx(&id).is_some(),
        S::MisuseCase(id) => project
            .element(id)
            .is_some_and(|e| e.kind() == aegis_model::ElementKind::MisuseCase),
        S::System(id) => crate::systems::is_system(project, id),
    }
}

fn join_visual_label(vid: String, label: String) -> String {
    if vid.is_empty() {
        label
    } else if label.is_empty() {
        vid
    } else {
        format!("{vid} · {label}")
    }
}

/// The notes of every open review thread the view shows (REV-03), one row
/// each: element, author, date and text. A thread about an element that is
/// gone, or that this build cannot read, is listed only when `all` is true.
/// Time O(notes x log n).
#[must_use]
pub fn open_note_rows(
    ws: &Workspace,
    threads: &[crate::review::ReviewThread],
    all: bool,
    shows: &dyn Fn(Selection) -> bool,
    catalog: &crate::i18n::Catalog,
    lang: crate::i18n::Language,
) -> Vec<Vec<String>> {
    use aegis_model::{ElementRef, ReviewTarget};
    let project = ws.project();
    let mut out = Vec::new();
    for thread in threads.iter().filter(|t| t.open) {
        let target = thread
            .notes
            .first()
            .and_then(|n| n.target.parse::<ReviewTarget>().ok())
            .or_else(|| thread.element.map(ReviewTarget::Element));
        let element = match target {
            Some(t) => match crate::review::selection_for_target(t) {
                Some(sel) => {
                    if !selection_exists(project, sel) {
                        all.then(|| catalog.tr("review-gone"))
                    } else {
                        let in_scope = match sel {
                            Selection::TreeNode(tree, _) => {
                                shows(sel) || shows(Selection::Tree(tree))
                            }
                            other => shows(other),
                        };
                        in_scope.then(|| {
                            join_visual_label(
                                pages::selection_visual_id(project, sel),
                                table::selection_label(project, sel),
                            )
                        })
                    }
                }
                None => match t {
                    ReviewTarget::Element(ElementRef::Project) => {
                        Some(catalog.tr("review-target-project"))
                    }
                    ReviewTarget::Element(ElementRef::ItemDescription) => {
                        Some(catalog.tr("item-description"))
                    }
                    ReviewTarget::Element(ElementRef::ItemScope) => Some(catalog.tr("item-scope")),
                    ReviewTarget::Element(elem) => {
                        let gone = matches!(elem, ElementRef::Element(id) if project.element(id).is_none());
                        if gone {
                            all.then(|| catalog.tr("review-gone"))
                        } else {
                            element_label(project, elem, all, shows, catalog)
                        }
                    }
                    _ => all.then(|| catalog.tr("review-gone")),
                },
            },
            None => all.then(|| catalog.tr("review-gone")),
        };
        let Some(element) = element else {
            continue;
        };
        out.extend(thread.notes.iter().map(|note| {
            vec![
                element.clone(),
                note.author.clone(),
                crate::time::format_ms_lang(note.created_ms, lang),
                note.text.clone(),
            ]
        }));
    }
    out
}

/// Every external reference (TRC-01) of the elements the view shows, one row
/// each: element, system, key, title and address. `all` and `shows` are the
/// view: see [`trace_link_rows`].
/// Time O(references x log n).
#[must_use]
pub fn external_ref_rows(
    ws: &Workspace,
    all: bool,
    shows: &dyn Fn(Selection) -> bool,
    catalog: &crate::i18n::Catalog,
) -> Vec<Vec<String>> {
    let project = ws.project();
    let mut out = Vec::new();
    for (target, refs, _) in project.all_external_refs() {
        let Some(element) = element_label(project, target, all, shows, catalog) else {
            continue;
        };
        out.extend(refs.iter().map(|r| {
            vec![
                element.clone(),
                r.system.key().to_owned(),
                r.key.to_string(),
                r.title.to_string(),
                r.url.to_string(),
            ]
        }));
    }
    out
}

/// Every trace link (TRC-02) whose two ends the view shows, one row each:
/// source, relation, target, and whether the source changed since the link was
/// confirmed. With `all` true the view shows everything; `shows` says which
/// elements it shows otherwise. Time O(links x log n).
#[must_use]
pub fn trace_link_rows(
    ws: &Workspace,
    all: bool,
    shows: &dyn Fn(Selection) -> bool,
    catalog: &crate::i18n::Catalog,
    lang: crate::i18n::Language,
) -> Vec<Vec<String>> {
    let project = ws.project();
    project
        .trace_links()
        .filter_map(|(from, to, link, _)| {
            Some(vec![
                element_label(project, from, all, shows, catalog)?,
                project
                    .methodology()
                    .vocabulary_label(
                        aegis_model::Vocabulary::TraceRelation,
                        &link.kind,
                        lang.code(),
                    )
                    .unwrap_or(&link.kind)
                    .to_owned(),
                element_label(project, to, all, shows, catalog)?,
                catalog.tr(if project.is_suspect(from, to) {
                    "trace-suspect"
                } else {
                    "trace-confirmed"
                }),
            ])
        })
        .collect()
}

/// The headers of [`trace_link_rows`].
#[must_use]
pub fn trace_link_headers(catalog: &crate::i18n::Catalog) -> Vec<String> {
    [
        "trace-source",
        "trace-relation",
        "trace-target",
        "trace-status",
    ]
    .map(|id| catalog.tr(id))
    .to_vec()
}

/// The headers of [`external_ref_rows`] with the message catalog.
#[must_use]
pub fn external_ref_headers(catalog: &crate::i18n::Catalog) -> Vec<String> {
    [
        "external-element",
        "external-system",
        "external-key",
        "document-title",
        "document-link",
    ]
    .map(|id| catalog.tr(id))
    .to_vec()
}

impl Traceability {
    /// The coverage table: headers, then one `covered / total` row each.
    #[must_use]
    pub fn coverage_table(
        &self,
        catalog: &crate::i18n::Catalog,
    ) -> (Vec<String>, Vec<Vec<String>>) {
        (
            vec![catalog.tr("trace-coverage"), catalog.tr("trace-covered")],
            self.coverage
                .iter()
                .map(|c| vec![catalog.tr(c.label), format!("{} / {}", c.covered, c.total)])
                .collect(),
        )
    }

    /// The matrix with the pack's element names as headers. `requirements`
    /// names a column placed after the goals, for a project that has any.
    #[must_use]
    pub fn matrix_table(
        &self,
        names: &aegis_model::ElementNamesDef,
        requirements: Option<String>,
    ) -> (Vec<String>, Vec<Vec<String>>) {
        let mut headers = [
            &names.threat_scenario.singular,
            &names.damage_scenario.plural,
            &names.attack_tree.singular,
            &names.cybersecurity_goal.plural,
            &names.cybersecurity_claim.singular,
            &names.security_control.plural,
        ]
        .map(ToString::to_string)
        .to_vec();
        let with_requirements = requirements.is_some();
        if let Some(title) = requirements {
            headers.insert(4, title);
        }
        let rows = self
            .rows
            .iter()
            .map(|r| {
                let mut row = [
                    &r.threat,
                    &r.damages,
                    &r.tree,
                    &r.goals,
                    &r.claim,
                    &r.controls,
                ]
                .map(Clone::clone)
                .to_vec();
                if with_requirements {
                    row.insert(4, r.requirements.clone());
                }
                row
            })
            .collect();
        (headers, rows)
    }
}
