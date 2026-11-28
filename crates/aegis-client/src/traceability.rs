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
    /// The threat as `visual id · name`.
    pub threat: String,
    /// Damage scenarios it leads to.
    pub damages: String,
    /// Its attack tree.
    pub tree: String,
    /// Cybersecurity goals.
    pub goals: String,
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
        with_damage.push(!damages.is_empty());
        with_tree.push(!tree.is_empty());
        answered.push(!goals.is_empty() || !claim.is_empty());
        rows.push(TraceRow {
            threat: format!(
                "{} · {}",
                pages::selection_visual_id(project, threat),
                table::selection_label(project, threat)
            ),
            damages: ids(&damages),
            tree: ids(&tree),
            goals: ids(&goals),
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

/// Every external reference (TRC-01) of the elements `shows` accepts, one row
/// each: element, system, key, title and address. References of the project
/// and the item definition are always listed.
/// Time O(references x log n).
#[must_use]
pub fn external_ref_rows(ws: &Workspace, shows: &dyn Fn(Selection) -> bool) -> Vec<Vec<String>> {
    use aegis_model::{ElementRef, Reason};
    let project = ws.project();
    let mut out = Vec::new();
    for (target, refs, _) in project.all_external_refs() {
        let element = match crate::inspector::reason_target(Reason::OwnerExcluded(target)) {
            Some(s) if !shows(s) => continue,
            Some(s) => format!(
                "{} · {}",
                pages::selection_visual_id(project, s),
                table::selection_label(project, s)
            ),
            None => match target {
                ElementRef::ItemDescription => "Item description",
                ElementRef::ItemScope => "Item scope",
                _ => "Project",
            }
            .to_owned(),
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

    /// The matrix with the pack's element names as headers.
    #[must_use]
    pub fn matrix_table(
        &self,
        names: &aegis_model::ElementNamesDef,
    ) -> (Vec<String>, Vec<Vec<String>>) {
        (
            [
                &names.threat_scenario.singular,
                &names.damage_scenario.plural,
                &names.attack_tree.singular,
                &names.cybersecurity_goal.plural,
                &names.cybersecurity_claim.singular,
                &names.security_control.plural,
            ]
            .map(ToString::to_string)
            .to_vec(),
            self.rows
                .iter()
                .map(|r| {
                    [
                        &r.threat,
                        &r.damages,
                        &r.tree,
                        &r.goals,
                        &r.claim,
                        &r.controls,
                    ]
                    .map(Clone::clone)
                    .to_vec()
                })
                .collect(),
        )
    }
}
