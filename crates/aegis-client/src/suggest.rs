//! Attack steps the app proposes for the shown attack tree (089).
//!
//! The steps come from a small table: ways to carry out an attack of the
//! linked threat's category, written for the threatened asset. Everything
//! else in a proposal is a fact of the project: it cites the tree, the
//! threat and the threat's own catalog references, and it is unrated, since
//! rating is the analyst's work. The table needs no server and no model.
//!
//! With a server whose administrator allows it, the steps come from the
//! company's own model instead, each with its reason ([`branch_of`]).
//!
//! Every proposal is checked against a scratch copy of the [`Project`]
//! before the [`SuggestionBranch`] is returned, so it can always be
//! accepted.
//!

use std::collections::BTreeSet;
use std::sync::Arc;

use aegis_model::{
    Citation, ElementRef, EntityKind, GateKind, GhostPreview, MAX_CITATION_NOTE_CHARS, Node,
    NodeId, NodeIdx, Op, OpCodec, Project, Provenance, SuggestionBranch, SuggestionError,
    SuggestionId, SuggestionItem, TreeId,
};
use aegis_proto as pb;

use crate::i18n::Catalog;
use crate::phrase::{Explain as _, Phrase};
use crate::view::{SuggestionRow, UiState, shown_tree};
use crate::workspace::Workspace;

/// Maximum number of ghost steps proposed per request.
pub const MAX_PROPOSED_NODES: usize = 3;

/// One step in English and in Japanese; `{asset}` is the threatened asset.
type Step = (&'static str, &'static str);

/// Ways to carry out an attack of a threat category that hold for any item.
/// A category a customer's methodology adds, or a tree without a threat,
/// gets the ways in that every attack has.
const fn steps(category: &str) -> [Step; 3] {
    match category.as_bytes() {
        b"spoofing" => [
            (
                "Pose as a genuine sender or user of {asset}",
                "正規の送信者や利用者になりすまして{asset}を扱う",
            ),
            (
                "Use stolen credentials or keys to pass as genuine for {asset}",
                "盗んだ認証情報や鍵を使い、{asset}に対して正規の相手として振る舞う",
            ),
            (
                "Replay a recorded genuine message or session for {asset}",
                "記録しておいた正規の通信やセッションを{asset}に対して再送する",
            ),
        ],
        b"tampering" => [
            (
                "Change {asset} on the way between sender and receiver",
                "送信中の{asset}を書き換える",
            ),
            (
                "Change {asset} where it is stored or processed",
                "保存先または処理中の{asset}を書き換える",
            ),
            (
                "Use a maintenance or update path to change {asset}",
                "保守や更新の経路を使って{asset}を書き換える",
            ),
        ],
        b"repudiation" => [
            (
                "Act on {asset} with a shared or borrowed account",
                "共有アカウントや他人のアカウントで{asset}を操作する",
            ),
            (
                "Delete or change the records about {asset}",
                "{asset}に関する記録を削除または改変する",
            ),
            (
                "Act on {asset} where nothing is logged",
                "記録が残らない経路で{asset}を操作する",
            ),
        ],
        b"information-disclosure" => [
            (
                "Listen in on {asset} while it is sent",
                "送信中の{asset}を傍受する",
            ),
            (
                "Read {asset} from storage or a backup",
                "保存先やバックアップから{asset}を読み取る",
            ),
            (
                "Read {asset} through an account with too many rights",
                "権限が広すぎるアカウントを使って{asset}を読み取る",
            ),
        ],
        b"denial-of-service" => [
            (
                "Overload what {asset} depends on",
                "{asset}が依存する機能を過負荷にする",
            ),
            (
                "Block or jam the connection {asset} needs",
                "{asset}に必要な通信を遮断または妨害する",
            ),
            (
                "Make the component behind {asset} stop or restart",
                "{asset}を担う機器やサービスを停止または再起動させる",
            ),
        ],
        b"elevation-of-privilege" => [
            (
                "Use a flaw to gain higher rights over {asset}",
                "脆弱性を突いて{asset}に対する上位の権限を得る",
            ),
            (
                "Take over an account that controls {asset}",
                "{asset}を管理できるアカウントを乗っ取る",
            ),
            (
                "Reach {asset} through service access that was left open",
                "開いたままの保守用の入口から{asset}に到達する",
            ),
        ],
        _ => [
            (
                "Get in from a remote network",
                "遠隔のネットワークから侵入する",
            ),
            ("Get physical access", "物理的に接触する"),
            ("Get help from an insider", "内部の協力者を得る"),
        ],
    }
}

/// Steps for a technology, by the words that name it: `(words, categories,
/// step)`. Words are compared whole and with their case, so "scan" and
/// "anyone can" are not the CAN bus.
const TECHNOLOGY_STEPS: [(&[&str], &[&str], Step); 5] = [
    (
        &["CAN", "CAN-FD"],
        &["spoofing", "tampering"],
        (
            "Inject forged CAN frames to reach {asset}",
            "偽造したCANフレームを注入して{asset}に到達する",
        ),
    ),
    (
        &["CAN", "CAN-FD"],
        &["denial-of-service"],
        (
            "Flood the CAN bus that {asset} needs",
            "{asset}に必要なCANバスを大量のフレームで埋める",
        ),
    ),
    (
        &["Bluetooth", "BLE", "NFC", "Wi-Fi", "radio", "keyless"],
        &["spoofing"],
        (
            "Relay or replay the radio signal to reach {asset}",
            "無線信号を中継または再送して{asset}に到達する",
        ),
    ),
    (
        &["Bluetooth", "BLE", "NFC", "Wi-Fi", "radio", "keyless"],
        &["denial-of-service"],
        (
            "Jam the radio link that {asset} needs",
            "{asset}に必要な無線通信を妨害電波で止める",
        ),
    ),
    (
        &["JTAG", "SWD", "UART", "debug"],
        &["tampering", "information-disclosure"],
        (
            "Reach {asset} through the debug port",
            "デバッグポートから{asset}に到達する",
        ),
    ),
];

fn is_japanese(text: &str) -> bool {
    text.chars()
        .any(|c| matches!(c, '\u{3041}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}'))
}

/// Proposes up to [`MAX_PROPOSED_NODES`] steps for the shown attack tree of
/// `ws`: below the selected gate, next to the selected step, or below the
/// root.
///
/// # Errors
///
/// [`SuggestionError::NothingToSuggest`] if no attack tree is shown or it
/// already has every step this knows, and any error of the check against the
/// project.
pub fn suggest_tree_nodes(
    ws: &Workspace,
    ui: &UiState,
) -> Result<SuggestionBranch, SuggestionError> {
    let project = ws.project();
    let m = project.methodology();
    let tree_id = shown_tree(ws, ui).ok_or(SuggestionError::NothingToSuggest)?;
    let tree_idx = project
        .attack_tree_idx(&tree_id)
        .ok_or(SuggestionError::NothingToSuggest)?;
    let tree = project
        .attack_tree(tree_idx)
        .ok_or(SuggestionError::NothingToSuggest)?;

    // The selected gate, the gate of the selected step, or the root.
    let parent_idx: NodeIdx = ui
        .selected_node
        .and_then(|nid| tree.idx_of(&nid))
        .map_or_else(
            || tree.root(),
            |idx| {
                if tree.get(idx).is_some_and(|n| n.gate_kind().is_some()) {
                    idx
                } else {
                    tree.owner(idx).unwrap_or_else(|| tree.root())
                }
            },
        );
    let parent = tree
        .id_of(parent_idx)
        .ok_or(SuggestionError::NothingToSuggest)?;

    let threat = project
        .threat_scenarios()
        .find(|(_, _, t)| t.attack_tree() == Some(tree_idx));
    let asset = threat.and_then(|(_, _, t)| project.asset(t.asset()));
    let category = threat
        .filter(|_| asset.is_some())
        .and_then(|(_, _, t)| m.threat_category_key(t.category()))
        .unwrap_or_default();
    let asset_name = asset.map_or("", |a| a.name());

    // What the step is about, in the words of the project.
    let mut about = vec![asset_name];
    about.extend(threat.map(|(_, _, t)| t.name()));
    about.extend(
        asset
            .and_then(|a| a.component())
            .and_then(|c| project.component(c))
            .map(|c| c.name()),
    );
    about.extend(
        [tree.root(), parent_idx]
            .iter()
            .filter_map(|&n| tree.get(n).map(Node::label)),
    );
    let words: BTreeSet<&str> = about
        .iter()
        .flat_map(|text| text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-')))
        .collect();
    let japanese = about.iter().any(|text| is_japanese(text));

    let mut citations = vec![Citation::Element(ElementRef::Tree(tree_id))];
    if let Some((_, id, t)) = threat {
        citations.push(Citation::Element(ElementRef::Threat(id)));
        citations.extend(
            t.catalog_refs()
                .iter()
                .take(8)
                .cloned()
                .map(Citation::Catalog),
        );
    }

    let mut labels: BTreeSet<String> = tree
        .iter()
        .map(|(_, _, n)| n.label().to_lowercase())
        .collect();
    let index = u32::try_from(tree.len()).unwrap_or(u32::MAX);
    let position = u32::try_from(tree.children(parent_idx).len()).unwrap_or(u32::MAX);
    let mut branch = SuggestionBranch::new(SuggestionId::new_v7());
    let known = TECHNOLOGY_STEPS
        .iter()
        .filter(|(names, categories, _)| {
            categories.contains(&category) && names.iter().any(|n| words.contains(n))
        })
        .map(|&(_, _, step)| step)
        .chain(steps(category));
    let new = known
        .map(|(en, ja)| {
            let label = if japanese { ja } else { en }.replace("{asset}", asset_name);
            label
                .chars()
                .take(aegis_model::MAX_NAME_CHARS)
                .collect::<String>()
        })
        .filter(|label| labels.insert(label.to_lowercase()))
        .take(MAX_PROPOSED_NODES);
    for (added, label) in (0_u32..).zip(new) {
        let op = Op::AddTreeNode {
            tree: tree_id,
            parent,
            id: NodeId::new_v7(),
            node: Node::step(label.clone()),
            index: index.saturating_add(added),
            position: position.saturating_add(added),
            provenance: Provenance::default(),
        };
        branch.push(SuggestionItem::new(
            SuggestionId::new_v7(),
            label,
            vec![op],
            citations.clone(),
        )?)?;
    }
    if branch.is_empty() {
        return Err(SuggestionError::NothingToSuggest);
    }
    branch.validate(project)?;
    Ok(branch)
}

/// The model's ideas in `answer` as a branch to review, each with what
/// happens and why as its notes.
///
/// # Errors
///
/// The text of the refusal if an idea does not fit `project` (any more), and
/// if there is none.
pub fn branch_of(
    answer: &pb::ProposeAiMissedResponse,
    project: &Project,
) -> Result<SuggestionBranch, Phrase> {
    let codec = OpCodec::new(Arc::clone(project.methodology()));
    let decode = |ops: &[bytes::Bytes]| -> Result<Vec<Op>, Phrase> {
        ops.iter()
            .map(|op| codec.decode(op).map_err(|e| e.phrase()))
            .collect()
    };
    let mut setup = decode(&answer.setup_ops)?;
    let mut branch = SuggestionBranch::new(SuggestionId::new_v7());
    for idea in &answer.ideas {
        // ponytail: only the first idea brings the empty tree of a threat
        // that has none, so rejecting it first makes the others stale. The app
        // asks from an open tree, where there is no setup.
        let mut ops = std::mem::take(&mut setup);
        ops.extend(decode(&idea.encoded_ops)?);
        let named = |asset, category| {
            let lang = if is_japanese(&idea.title) { "ja" } else { "en" };
            let m = project.methodology();
            let label = m.threat_category_label_for_lang(category, lang)?;
            Some(format!("{} / {label}", project.asset(asset)?.name()))
        };
        let about = ops.iter().find_map(|op| match op {
            // An open tree says which threat it is about.
            Op::AddTreeNode { .. } => Some(String::new()),
            // The server sends the key of the category; people read its name,
            // in the language the idea is written in.
            Op::AddThreatScenario {
                asset, category, ..
            } => named(project.asset_idx(asset)?, *category),
            // The reason of a threat that is there already.
            Op::SetDescription {
                target: ElementRef::Threat(id),
                ..
            } => {
                let threat = project.threat_scenario(project.threat_scenario_idx(id)?)?;
                named(threat.asset(), threat.category())
            }
            _ => None,
        });
        let notes = [
            about.unwrap_or_else(|| idea.about.clone()),
            idea.story.replace('\n', " → "),
            idea.reason.clone(),
        ]
        .into_iter()
        .filter(|note| !note.trim().is_empty())
        .map(|note| {
            let short: String = note.chars().take(MAX_CITATION_NOTE_CHARS).collect();
            Citation::note(short)
        })
        .collect::<Result<_, _>>()
        .map_err(|e| e.phrase())?;
        SuggestionItem::new(SuggestionId::new_v7(), idea.title.as_str(), ops, notes)
            .and_then(|item| branch.push(item))
            .map_err(|e| e.phrase())?;
    }
    if branch.is_empty() {
        return Err(SuggestionError::NothingToSuggest.phrase());
    }
    branch.validate(project).map_err(|e| e.phrase())?;
    Ok(branch)
}

/// Converts the pending items of a [`SuggestionBranch`] into [`SuggestionRow`]s
/// for the UI, in the language of `words`.
#[must_use]
pub fn suggestion_rows(ws: &Workspace, words: &Catalog) -> Vec<SuggestionRow> {
    let Some(branch) = ws.suggestions() else {
        return Vec::new();
    };
    let m = ws.project().methodology();
    branch
        .items()
        .iter()
        .map(|item| {
            let (kind, detail_prefix) = match item.preview() {
                GhostPreview::TreeNode {
                    node, feasibility, ..
                } => {
                    let k = match node.gate_kind() {
                        None => "tree-kind-step",
                        Some(GateKind::Or) => "tree-kind-or",
                        Some(GateKind::And) => "tree-kind-and",
                        Some(GateKind::SeqAnd) => "tree-kind-seq",
                    };
                    let f = feasibility
                        .and_then(|l| {
                            m.feasibility_level_label_for_lang(l, words.language().code())
                        })
                        .map_or_else(|| words.tr("workbench-tree-detail-unrated"), str::to_owned);
                    (words.tr(k), f)
                }
                GhostPreview::Entity { .. } | GhostPreview::Modification { .. } => {
                    (String::new(), String::new())
                }
            };
            let mut notes: Vec<String> = Vec::new();
            let mut refs = Vec::new();
            for c in item.citations() {
                match c {
                    Citation::Catalog(r) => refs.push(m.display_catalog_ref(r).to_string()),
                    Citation::Note(n) => notes.push(n.to_string()),
                    Citation::Element(_) => {}
                }
            }
            // The reason is the last note, see `branch_of`.
            let reason = notes.pop().unwrap_or_default();
            let detail = [kind.clone(), detail_prefix]
                .into_iter()
                .chain(refs)
                .chain(notes)
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            SuggestionRow {
                id: item.id(),
                label: item.title().to_owned(),
                detail,
                reason,
                kind,
            }
        })
        .collect()
}

/// Where suggestions are asked for and shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuggestionPlace {
    /// An attack tree.
    Tree(TreeId),
    /// The threat scenarios of the project.
    Threats,
    /// The damage scenarios of the project.
    Damages,
}

impl SuggestionPlace {
    /// True if `item` adds or explains something here.
    #[must_use]
    pub fn has(self, item: &SuggestionItem) -> bool {
        match (self, item.preview()) {
            (Self::Tree(place), GhostPreview::TreeNode { tree, .. }) => place == *tree,
            (Self::Threats, GhostPreview::Entity { kind, .. }) => {
                *kind == EntityKind::ThreatScenario
            }
            (Self::Damages, GhostPreview::Entity { kind, .. }) => {
                *kind == EntityKind::DamageScenario
            }
            (Self::Threats, GhostPreview::Modification { .. }) => matches!(
                item.ops(),
                [Op::SetDescription {
                    target: ElementRef::Threat(_),
                    ..
                }]
            ),
            (Self::Damages, GhostPreview::Modification { .. }) => {
                matches!(item.ops(), [Op::SetImpactRationale { .. }])
            }
            _ => false,
        }
    }
}

/// A review action for the suggestions shown in one [`SuggestionPlace`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuggestionAction {
    /// Generates proposals in the context of the selected node.
    Generate {
        /// The node selected in the target tree, if any.
        selected_node: Option<NodeId>,
    },
    /// Asks why the threats or damage scenarios with the shortest texts are
    /// in the analysis.
    Explain,
    /// Accepts the suggestion item with this ID.
    Accept(SuggestionId),
    /// Rejects the suggestion item with this ID.
    Reject(SuggestionId),
    /// Accepts all items in the branch with this ID.
    AcceptAll(SuggestionId),
    /// Rejects all items in the branch with this ID.
    RejectAll(SuggestionId),
}

/// Reviews suggestions for `place`, returning whether project ops were queued.
/// Stale IDs and IDs of another place are refused before any mutation.
pub fn review(
    ws: &mut Workspace,
    place: SuggestionPlace,
    action: SuggestionAction,
    actor: &str,
    timestamp_ms: u64,
) -> Result<bool, Phrase> {
    use SuggestionAction::{Accept, AcceptAll, Explain, Generate, Reject, RejectAll};
    const NO_MODEL: Phrase = Phrase::Fixed("There is no model to ask");
    match action {
        Explain => Err(NO_MODEL),
        Generate { selected_node } => {
            // The table has steps only; threats and damage need the model.
            let SuggestionPlace::Tree(tree) = place else {
                return Err(NO_MODEL);
            };
            let ui = UiState {
                selected_tree: Some(tree),
                selected_node,
                ..UiState::default()
            };
            let branch = suggest_tree_nodes(ws, &ui).map_err(|e| e.phrase())?;
            ws.set_suggestions(Some(branch)).map_err(|e| e.phrase())?;
            Ok(false)
        }
        Accept(id) | Reject(id) => {
            const STALE: Phrase = Phrase::Fixed("That suggestion is no longer pending");
            let branch = ws.suggestions().ok_or(STALE)?;
            let item = branch.get(id).ok_or(STALE)?;
            if !place.has(item) {
                return Err("That suggestion belongs to a different context".into());
            }
            if matches!(action, Reject(_)) {
                ws.reject_suggestion(id).map_err(|e| e.phrase())?;
                return Ok(false);
            }
            ws.accept_suggestion(id, actor, timestamp_ms)
                .map_err(|e| e.phrase())?;
            Ok(true)
        }
        AcceptAll(id) | RejectAll(id) => {
            const STALE: Phrase = Phrase::Fixed("That suggestion branch is no longer pending");
            let branch = ws.suggestions().filter(|b| b.id() == id).ok_or(STALE)?;
            if !branch.items().iter().all(|item| place.has(item)) {
                return Err("That suggestion branch contains items of a different context".into());
            }
            if matches!(action, RejectAll(_)) {
                ws.reject_all_suggestions();
                return Ok(false);
            }
            ws.accept_all_suggestions(actor, timestamp_ms)
                .map(|count| count > 0)
                .map_err(|e| e.phrase())
        }
    }
}

#[cfg(test)]
mod tests {
    use aegis_model::{Methodology, Provenance, ProvenanceSource};

    use super::*;
    use crate::sample::sample_ops;
    use crate::view::Page;
    use crate::workspace::Origin;

    fn sample_workspace() -> (Workspace, UiState) {
        let m = Arc::new(Methodology::iso21434_r155().expect("builtin methodology"));
        let mut ws = Workspace::empty(Arc::clone(&m));
        let ops = sample_ops(&m, "alice", 1_000).expect("sample ops");
        ws.apply(ops, Origin::Edit).expect("apply sample");

        let first_threat = ws
            .project()
            .threat_scenarios()
            .next()
            .map(|(_, id, _)| id)
            .expect("sample threat");
        let ui = UiState {
            page: Page::Trees,
            selected_threat: Some(first_threat),
            ..UiState::default()
        };
        (ws, ui)
    }

    #[test]
    fn suggest_tree_nodes_produces_validated_ghost_steps_for_sample_project() {
        let (mut ws, ui) = sample_workspace();

        let branch = suggest_tree_nodes(&ws, &ui).expect("suggest tree nodes");
        assert!(!branch.is_empty());
        assert!(branch.len() <= MAX_PROPOSED_NODES);
        branch
            .validate(ws.project())
            .expect("valid against project");

        ws.set_suggestions(Some(branch)).expect("set suggestions");
        let rows = suggestion_rows(&ws, &crate::i18n::english());
        assert_eq!(rows.len(), MAX_PROPOSED_NODES);
        assert!(rows.iter().all(|r| r.kind == "Step"));

        // Accepting one suggestion applies it with ProvenanceSource::Ai.
        let first_id = rows[0].id;
        let tree_id = shown_tree(&ws, &ui).expect("shown tree");
        let tree_idx = ws.project().attack_tree_idx(&tree_id).expect("tree idx");
        let before_len = ws.project().attack_tree(tree_idx).expect("tree").len();

        ws.accept_suggestion(first_id, "bob", 2_000)
            .expect("accept first suggestion");
        let after_tree = ws.project().attack_tree(tree_idx).expect("tree");
        assert_eq!(after_tree.len(), before_len + 1);
        assert_eq!(
            ws.project()
                .attack_tree_provenance(tree_idx)
                .map(Provenance::source),
            Some(ProvenanceSource::Ai)
        );
        assert_eq!(
            ws.project()
                .attack_tree_provenance(tree_idx)
                .map(Provenance::actor),
            Some("bob")
        );
    }

    /// Every gate of every analysis that ships with the app.
    #[test]
    fn suggestions_state_only_what_the_project_says() {
        use crate::demo::demo_workspace;
        use crate::examples::{EXAMPLES, example_workspace};
        use crate::i18n::Language;

        let mut shipped: Vec<(Workspace, bool)> = EXAMPLES
            .iter()
            .map(|e| example_workspace(e.key, Language::En).expect("example").0)
            .map(|ws| (ws, false))
            .collect();
        shipped.push((demo_workspace(Language::En), false));
        shipped.push((demo_workspace(Language::Ja), true));
        let mut gates = 0;
        for (ws, japanese) in &shipped {
            let project = ws.project();
            for (_, threat_id, threat) in project.threat_scenarios() {
                let Some(tree_idx) = threat.attack_tree() else {
                    continue;
                };
                let tree = project.attack_tree(tree_idx).expect("tree");
                let asset = project.asset(threat.asset()).expect("asset").name();
                for (_, id, _) in tree.iter().filter(|(_, _, n)| n.gate_kind().is_some()) {
                    gates += 1;
                    let ui = UiState {
                        selected_threat: Some(threat_id),
                        selected_node: Some(id),
                        ..UiState::default()
                    };
                    let branch = suggest_tree_nodes(ws, &ui).expect("suggestions");
                    assert_eq!(branch.len(), MAX_PROPOSED_NODES);
                    for item in branch.items() {
                        let title = item.title();
                        assert!(title.contains(asset), "{title}: {asset}");
                        assert_eq!(is_japanese(title), *japanese, "{title}");
                        // Rating the step is left to the analyst.
                        assert!(matches!(item.ops(), [Op::AddTreeNode { .. }]));
                        // The references are those of the threat.
                        assert!(item.citations().iter().all(|c| match c {
                            Citation::Catalog(r) => threat.catalog_refs().contains(r),
                            Citation::Element(_) => true,
                            Citation::Note(_) => false,
                        }));
                    }
                }
            }
        }
        assert!(gates > 90, "{gates}");
    }

    #[test]
    fn a_technology_is_suggested_only_where_the_project_names_it() {
        let (mut ws, ui) = sample_workspace();
        let titles = |ws: &Workspace| -> Vec<String> {
            let branch = suggest_tree_nodes(ws, &ui).expect("suggestions");
            branch
                .items()
                .iter()
                .map(|i| i.title().to_owned())
                .collect()
        };
        let threat = ui.selected_threat.expect("threat");
        for (name, can) in [("Anyone can scan it", false), ("Spoofed CAN frame", true)] {
            let rename = Op::RenameThreatScenario {
                id: threat,
                name: name.into(),
                provenance: Provenance::default(),
            };
            ws.apply(vec![rename], Origin::Edit).expect("rename");
            assert_eq!(
                titles(&ws).iter().any(|t| t.contains("CAN ")),
                can,
                "{name}"
            );
        }
        // Each accepted step is not proposed again, until none is left.
        let mut seen = BTreeSet::new();
        while let Ok(branch) = suggest_tree_nodes(&ws, &ui) {
            assert!(
                branch
                    .items()
                    .iter()
                    .all(|i| seen.insert(i.title().to_owned()))
            );
            ws.set_suggestions(Some(branch)).expect("stage");
            ws.accept_all_suggestions("bob", 2_000).expect("accept");
        }
        assert!(seen.len() > MAX_PROPOSED_NODES);
    }

    #[test]
    fn tree_review_stages_and_rejects_without_edits() {
        use SuggestionAction::{Accept, AcceptAll, Generate, Reject, RejectAll};
        let (mut ws, ui) = sample_workspace();
        let tree = shown_tree(&ws, &ui).expect("sample tree");
        let before = ws.project().snapshot_digest().expect("snapshot");
        let pending = ws.pending_batches();
        let undo = ws.edits().count();
        let review = |ws: &mut Workspace, tree, action| {
            review(ws, SuggestionPlace::Tree(tree), action, "bob", 2_000)
        };
        let generate = Generate {
            selected_node: None,
        };
        assert_eq!(review(&mut ws, tree, generate), Ok(false));
        assert_eq!(ws.project().snapshot_digest().expect("staged"), before);
        assert_eq!((ws.pending_batches(), ws.edits().count()), (pending, undo));
        let branch = ws.suggestions().expect("staged suggestions").clone();
        let item = branch.items()[0].id();
        let other = TreeId::new_v7();
        assert!(review(&mut ws, other, generate).is_err());
        assert_eq!(
            review(&mut ws, other, Accept(item)).err(),
            Some("That suggestion belongs to a different context".into())
        );
        assert_eq!(
            review(&mut ws, other, RejectAll(branch.id())).err(),
            Some("That suggestion branch contains items of a different context".into())
        );
        assert_eq!(ws.suggestions(), Some(&branch));
        assert_eq!(review(&mut ws, tree, Reject(item)), Ok(false));
        assert_eq!(
            review(&mut ws, tree, Accept(item)).err(),
            Some("That suggestion is no longer pending".into())
        );
        assert_eq!(review(&mut ws, tree, generate), Ok(false));
        let next = ws.suggestions().expect("replacement suggestions").clone();
        assert_eq!(
            review(&mut ws, tree, AcceptAll(branch.id())).err(),
            Some("That suggestion branch is no longer pending".into())
        );
        assert_eq!(ws.suggestions(), Some(&next));
        assert_eq!(review(&mut ws, tree, RejectAll(next.id())), Ok(false));
        assert!(ws.suggestions().is_none());
        assert_eq!(ws.project().snapshot_digest().expect("rejected"), before);
        assert_eq!((ws.pending_batches(), ws.edits().count()), (pending, undo));
        assert!(!ws.can_redo());
    }

    #[test]
    fn tree_review_accepts_previewed_nodes_with_ai_provenance_and_one_undo() {
        use SuggestionAction::{Accept, AcceptAll, Generate};
        let generate = Generate {
            selected_node: None,
        };
        for bulk in [false, true] {
            let (mut ws, ui) = sample_workspace();
            let tree = shown_tree(&ws, &ui).expect("sample tree");
            let tree_idx = ws.project().attack_tree_idx(&tree).expect("tree index");
            let pending = ws.pending_batches();
            let undo = ws.edits().count();
            let review = |ws: &mut Workspace, action| {
                review(ws, SuggestionPlace::Tree(tree), action, "bob", 2_000)
            };
            assert_eq!(review(&mut ws, generate), Ok(false));
            let branch = ws.suggestions().expect("staged suggestions");
            let (_, mut ghosts) = branch.preview_tree(ws.project(), tree).expect("ghosts");
            let action = if bulk {
                assert!(ghosts.len() > 1);
                AcceptAll(branch.id())
            } else {
                ghosts.truncate(1);
                Accept(ghosts[0].suggestion_id)
            };
            assert_eq!(review(&mut ws, action), Ok(true));
            let after = ws.project().attack_tree(tree_idx).expect("tree");
            assert!(ghosts.iter().all(|g| after.idx_of(&g.node_id).is_some()));
            let ai = Provenance::new("bob", 2_000, ProvenanceSource::Ai);
            assert_eq!(ws.project().attack_tree_provenance(tree_idx), Some(&ai));
            let state = (ws.pending_batches(), ws.edits().count());
            assert_eq!(state, (pending + 1, undo + 1));
            ws.undo().expect("undo acceptance");
            let undone = ws.project().attack_tree(tree_idx).expect("tree");
            assert!(ghosts.iter().all(|g| undone.idx_of(&g.node_id).is_none()));
            assert_eq!(ws.edits().count(), undo);
        }
    }
}
