//! The errors of the project model and of an edit's operations.

use aegis_model::{EntityKind, ModelError, SuggestionError};

use super::too_many;
use crate::phrase::{Explain, Phrase};

/// The catalog id of the word for `kind`.
pub(crate) fn kind_id(kind: EntityKind) -> &'static str {
    use EntityKind as K;
    match kind {
        K::Component => "kind-component",
        K::Interface => "kind-interface",
        K::DataFlow => "kind-data-flow",
        K::TrustBoundary => "kind-trust-boundary",
        K::Asset => "kind-asset",
        K::DamageScenario => "kind-damage-scenario",
        K::ThreatScenario => "kind-threat-scenario",
        K::AttackTree => "kind-attack-tree",
        K::TreeNode => "kind-tree-node",
        K::SecurityControl => "kind-control",
        K::CybersecurityGoal => "kind-goal",
        K::CybersecurityClaim => "kind-claim",
        K::Assumption => "kind-assumption",
        K::SharedStep => "kind-shared-step",
        K::Condition => "kind-condition",
        K::Party => "kind-party",
        // A new kind reads as "element" until it has its own word.
        _ => "kind-element",
    }
}

/// `id` with the word for one kind of element.
fn of_kind(id: &'static str, kind: &'static str) -> Phrase {
    Phrase::new(id).with_phrase("kind", Phrase::new(kind))
}

fn exists(kind: &'static str) -> Phrase {
    of_kind("model-exists", kind)
}

fn gone(kind: &'static str) -> Phrase {
    of_kind("model-gone", kind)
}

fn name_empty(kind: &'static str) -> Phrase {
    of_kind("model-name-empty", kind)
}

fn name_too_long(kind: &'static str, max: usize) -> Phrase {
    of_kind("model-name-too-long", kind).with("max", max)
}

/// `id` with one kind of element and the word for what it is linked to.
fn pair(id: &'static str, kind: &'static str, what: &'static str) -> Phrase {
    of_kind(id, kind).with_phrase("what", Phrase::new(what))
}

fn already(kind: &'static str, what: &'static str) -> Phrase {
    pair("model-already-linked", kind, what)
}

fn not_linked(kind: &'static str, what: &'static str) -> Phrase {
    pair("model-not-linked", kind, what)
}

/// The element still points at one other element.
fn still_linked(kind: &'static str, what: &'static str) -> Phrase {
    pair("model-still-linked", kind, what)
}

/// The element still has something of its own.
fn still_some(kind: &'static str, what: &'static str) -> Phrase {
    pair("model-still-some", kind, what)
}

/// The element still has `n` things of its own.
fn still_has(kind: &'static str, what: &'static str, n: impl ToString) -> Phrase {
    pair("model-still-has", kind, what).with("n", n)
}

/// `n` other elements still point at the element.
fn still_used(kind: &'static str, what: &'static str, n: impl ToString) -> Phrase {
    pair("model-still-used", kind, what).with("n", n)
}

fn unknown_choice(what: &'static str) -> Phrase {
    Phrase::new("model-unknown-choice").with_phrase("what", Phrase::new(what))
}

fn twice(what: &'static str) -> Phrase {
    Phrase::new("model-twice").with_phrase("what", Phrase::new(what))
}

impl Explain for ModelError {
    // One arm per error, so the length follows the number of errors.
    #[allow(clippy::too_many_lines)]
    fn phrase(&self) -> Phrase {
        use ModelError as E;
        match self {
            E::NotVersion7 | E::InvalidUuid => Phrase::new("model-bad-id"),

            // Attack tree nodes.
            E::DuplicateId(_) => exists("kind-tree-node"),
            E::UnknownNode(_) | E::UnknownTreeNode { .. } => gone("kind-tree-node"),
            E::NotAGate(_) => Phrase::new("model-step-children"),
            E::ChildrenNotEmpty => Phrase::new("model-new-node-children"),
            E::CapacityExceeded => Phrase::new("model-tree-full"),
            E::DuplicateEdge { .. } => Phrase::new("model-edge-twice"),
            E::NotLinked { .. } => Phrase::new("model-not-a-child"),
            E::WouldCreateCycle { .. } | E::Cycle(_) => Phrase::new("model-tree-cycle"),
            E::EmptyGate(_) => Phrase::new("model-gate-empty"),
            E::MissingLeafValue(_) => Phrase::new("model-step-unrated"),
            E::NotAStep { .. } => Phrase::new("model-not-a-step"),
            E::BareTreeNodeRequired { .. } => Phrase::new("model-node-not-bare"),
            E::BadNodePlacement => Phrase::new("model-node-placement"),
            E::CannotRemoveRoot => Phrase::new("model-remove-root"),
            E::NodeHasChildren(_) => Phrase::new("model-node-children"),
            E::NodeIsShared(_) => Phrase::new("model-node-shared"),
            E::NodeIsRated(_) | E::SharedStepIsRated(_) | E::StepIsRated { .. } => {
                Phrase::new("model-step-rated")
            }
            E::NodeUsesSharedStep { .. } => Phrase::new("model-uses-shared-step"),
            E::NodeNotShared { .. } => Phrase::new("model-no-shared-step"),
            E::FragmentRole(_) => Phrase::new("model-fragment-role"),
            E::NodeUsesFragment { .. } => Phrase::new("model-uses-fragment"),
            E::NodeNotFragment { .. } => Phrase::new("model-no-fragment"),
            E::FragmentCycle(_) => Phrase::new("model-fragment-cycle"),
            E::FragmentDepth { max } => Phrase::new("model-fragment-depth").with("max", max),
            E::TooManyFragmentReferences { max, .. } => too_many("many-fragment-steps", max),
            E::FragmentInUse { users, .. } => still_used("kind-fragment", "many-steps", users),
            E::TreeTooLargeForOneOp { max, .. } | E::TooManyAttackTreeNodes { max, .. } => {
                too_many("many-tree-nodes", max)
            }
            E::NoAttackTree(_) => Phrase::new("model-threat-no-tree"),
            E::DuplicateStepFeasibility { .. } => Phrase::new("model-step-rated-twice"),
            E::TooManyStepMitigations { max, .. } => too_many("many-mitigations", max),

            // An element that is already there.
            E::DuplicateAsset(_) => exists("kind-asset"),
            E::DuplicateDamageScenario(_) => exists("kind-damage-scenario"),
            E::DuplicateThreatScenario(_) => exists("kind-threat-scenario"),
            E::DuplicateAttackTree(_) => exists("kind-attack-tree"),
            E::DuplicateSecurityControl(_) => exists("kind-control"),
            E::DuplicateCybersecurityGoal(_) => exists("kind-goal"),
            E::DuplicateCybersecurityClaim(_) => exists("kind-claim"),
            E::DuplicatePartyId(_) => exists("kind-party"),
            E::DuplicateConditionId(_) => exists("kind-condition"),
            E::DuplicateAssumptionId(_) => exists("kind-assumption"),
            E::DuplicateSharedStep(_) => exists("kind-shared-step"),
            E::DuplicateElement(_) => exists("kind-element"),
            E::DuplicateComponent(_) => exists("kind-component"),
            E::DuplicateInterface(_) => exists("kind-interface"),
            E::DuplicateDataFlow(_) => exists("kind-data-flow"),
            E::DuplicateTrustBoundary(_) => exists("kind-trust-boundary"),

            // An element that is not there, often because another user
            // removed it.
            E::UnknownAsset(_) => gone("kind-asset"),
            E::UnknownDamageScenario(_) => gone("kind-damage-scenario"),
            E::UnknownThreatScenario(_) => gone("kind-threat-scenario"),
            E::UnknownAttackTree(_) => gone("kind-attack-tree"),
            E::UnknownSecurityControl(_) => gone("kind-control"),
            E::UnknownCybersecurityGoal(_) => gone("kind-goal"),
            E::UnknownCybersecurityClaim(_) => gone("kind-claim"),
            E::UnknownParty(_) => gone("kind-party"),
            E::UnknownCondition(_) => gone("kind-condition"),
            E::UnknownAssumption(_) => gone("kind-assumption"),
            E::UnknownSharedStep(_) => gone("kind-shared-step"),
            E::UnknownElement(_) => gone("kind-element"),
            E::UnknownComponent(_) => gone("kind-component"),
            E::UnknownInterface(_) => gone("kind-interface"),
            E::UnknownDataFlow(_) => gone("kind-data-flow"),
            E::UnknownTrustBoundary(_) => gone("kind-trust-boundary"),

            // Requirements, systems and the other general elements.
            E::InvalidAttributeKey { .. } => Phrase::new("model-attribute-key"),
            E::InvalidAttributeValue { .. } => Phrase::new("model-attribute-value"),
            E::TooManyAttributes { max, .. } => too_many("many-attributes", max),
            E::ElementHasAttributes { count, .. } => {
                still_has("kind-element", "many-attributes", count)
            }
            E::LinkNotAllowed { .. } => Phrase::new("model-link-not-allowed"),
            E::DuplicateElementLink { .. } => Phrase::new("model-link-twice"),
            E::ElementLinkMissing { .. } => Phrase::new("model-link-missing"),
            E::TooManyElementLinks { max, .. } => too_many("many-links", max),
            E::ElementHasLinks { count, .. } => still_has("kind-element", "many-links", count),
            E::ThreatLinkedFromElements { elements, .. } => {
                still_used("kind-threat-scenario", "many-elements", elements)
            }
            E::ComponentLinkedFromElements { elements, .. } => {
                still_used("kind-component", "many-elements", elements)
            }
            E::LinkedFromElements { kind, elements } => {
                still_used(kind_id(*kind), "many-elements", elements)
            }
            E::NotASystem { .. } => Phrase::new("model-not-a-system"),
            E::SystemHasComponents { components, .. } => {
                still_has("kind-system", "many-components", components)
            }

            // Names and texts.
            E::EmptyName { kind } => name_empty(kind_id(*kind)),
            E::PartyNameEmpty => name_empty("kind-party"),
            E::ConditionNameEmpty => name_empty("kind-condition"),
            E::NameTooLong { kind, max } => name_too_long(kind_id(*kind), *max),
            E::PartyNameTooLong { max } => name_too_long("kind-party", *max),
            E::ConditionNameTooLong { max } => name_too_long("kind-condition", *max),
            E::DescriptionTooLong { max } => Phrase::new("model-text-too-long").with("max", max),
            E::InvalidText => Phrase::new("model-text-control"),
            E::DescriptionTotalTooLarge { max } => {
                Phrase::new("model-texts-too-large").with("max", max)
            }
            E::DescriptionNotCleared { kind } => still_some(kind_id(*kind), "part-description"),
            E::NoDescription => Phrase::new("model-no-description"),
            E::TooManyTranslations { max } => too_many("many-translations", max),
            E::TooManyLanguages { max } => too_many("many-languages", max),
            E::DuplicateLanguage => Phrase::new("model-language-twice"),
            E::EmptyActor => Phrase::new("model-actor-empty"),
            E::ActorTooLong { max } => Phrase::new("model-actor-too-long").with("max", max),

            // External references and trace links.
            E::ExternalRefsNotCleared { kind } => still_some(kind_id(*kind), "part-external-refs"),
            E::InvalidExternalRef { position } => {
                Phrase::new("model-external-ref").with("n", position)
            }
            E::TooManyExternalRefs { max } => too_many("many-external-refs", max),
            E::TraceLinksNotRemoved { kind } => still_some(kind_id(*kind), "part-trace-links"),
            E::InvalidTraceLink => Phrase::new("model-trace-link"),
            E::TooManyTraceLinks { max } => too_many("many-trace-links", max),

            // Conditions and assumptions.
            E::TooManyParties { max } => too_many("many-parties", max),
            E::TooManyConditions { max } => too_many("many-conditions", max),
            E::TooManyAssumptions { max } => too_many("many-assumptions", max),
            E::TooManySharedSteps { max } => too_many("many-shared-steps", max),
            E::ConditionNotLinked { .. } | E::StepConditionNotLinked { .. } => {
                not_linked("kind-element", "kind-condition")
            }
            E::ConditionAlreadyNeeded { .. } | E::StepConditionAlreadyNeeded { .. } => {
                already("kind-element", "kind-condition")
            }
            E::UnsupportedConditionTarget { .. } => Phrase::new("model-condition-target"),
            E::TooManyConditionLinks { max } => too_many("many-conditions-of-one", max),
            E::ElementNeedsConditions { conditions, .. } => {
                still_has("kind-element", "many-conditions", conditions)
            }
            E::ConditionInUse {
                elements, steps, ..
            } => Phrase::new("model-condition-in-use")
                .with("elements", elements)
                .with("steps", steps),
            E::AssumptionHasExclusions { excludes, .. } => {
                still_has("kind-assumption", "many-exclusions", excludes)
            }
            E::AssumptionInUse { claims, .. } => {
                still_used("kind-assumption", "many-claims", claims)
            }
            E::SharedStepInUse { users, .. } => still_used("kind-shared-step", "many-steps", users),
            E::TooManyAssumptionExcludes { max } => too_many("many-exclusions", max),
            E::TooManyClaimAssumptions { max } => too_many("many-assumptions", max),
            E::ClaimAssumptionAlreadyLinked { .. } => already("kind-claim", "kind-assumption"),
            E::ClaimAssumptionNotLinked { .. } => not_linked("kind-claim", "kind-assumption"),

            // Choices the methodology does not have.
            E::UnknownImpactCategory(_) => unknown_choice("vocab-impact-category"),
            E::UnknownLevel { .. } => unknown_choice("vocab-level"),
            E::UnknownFeasibilityLevel(_) => unknown_choice("vocab-feasibility-level"),
            E::UnknownFeasibilityFactor(_) => unknown_choice("vocab-feasibility-factor"),
            E::UnknownFactorLevel { .. } => unknown_choice("vocab-factor-level"),
            E::UnknownRiskLevel(_) => unknown_choice("vocab-risk-level"),
            E::UnknownProperty(_) => unknown_choice("vocab-property"),
            E::UnknownThreatCategory(_) => unknown_choice("vocab-threat-category"),
            E::UnknownCatalogScheme(_) => unknown_choice("vocab-catalog-scheme"),
            E::UnknownInterfaceKind(_) => unknown_choice("vocab-interface-kind"),
            E::UnknownAttackType(_) => unknown_choice("vocab-attack-type"),
            E::UnknownAttackerType(_) => unknown_choice("vocab-attacker-type"),
            E::UnknownControlKind(_) => unknown_choice("vocab-control-kind"),
            E::DuplicateImpactCategory(_) => twice("vocab-impact-category"),

            // Components, interfaces, data flows and trust boundaries.
            E::ChildComponentSystem { .. } => Phrase::new("model-child-system"),
            E::ComponentHasSystem { .. } => Phrase::new("model-in-system"),
            E::ComponentHasPosition { .. } => still_some("kind-component", "part-position"),
            E::ComponentCycle { .. } => Phrase::new("model-component-cycle"),
            E::ComponentDepthExceeded { max, .. } => {
                Phrase::new("model-component-depth").with("max", max)
            }
            E::ComponentHasChildren { children, .. } => {
                still_has("kind-component", "many-child-components", children)
            }
            E::ComponentHasInterfaces { interfaces, .. } => {
                still_has("kind-component", "many-interfaces", interfaces)
            }
            E::ComponentInDataFlow { flows, .. } => {
                still_used("kind-component", "many-data-flows", flows)
            }
            E::ComponentInTrustBoundary { boundaries, .. } => {
                still_used("kind-component", "many-trust-boundaries", boundaries)
            }
            E::ComponentHasSteps { steps, .. } => still_used("kind-component", "many-steps", steps),
            E::InterfaceHasSteps { steps, .. } => still_used("kind-interface", "many-steps", steps),
            E::ComponentHasControls { controls, .. } => {
                still_has("kind-component", "many-controls", controls)
            }
            E::InterfaceHasControls { controls, .. } => {
                still_has("kind-interface", "many-controls", controls)
            }
            E::ComponentHasAssets { assets, .. } => {
                still_used("kind-component", "many-assets", assets)
            }
            E::AssetHasComponent { .. } => still_linked("kind-asset", "kind-component"),
            E::InterfaceInUse { flows, .. } => {
                still_used("kind-interface", "many-data-flows", flows)
            }
            E::InterfaceNotOnEndpoint { .. } => Phrase::new("model-interface-endpoint"),
            E::DuplicateBoundaryComponent { .. } => {
                already("kind-trust-boundary", "kind-component")
            }
            E::BoundaryComponentNotLinked { .. } => {
                not_linked("kind-trust-boundary", "kind-component")
            }
            E::TooManyBoundaryMembers { max, .. } => too_many("many-components", max),

            // Assets and scenarios.
            E::InvalidCatalogId { syntax, .. } => {
                Phrase::new("model-catalog-id").with("syntax", syntax)
            }
            E::NoSecurityProperties(_) => Phrase::new("model-asset-no-property"),
            E::PropertyNotOnAsset { .. } => not_linked("kind-asset", "vocab-property"),
            E::PropertyInUse { threats, .. } => {
                still_used("vocab-property", "many-threat-scenarios", threats)
            }
            E::AssetInUse { threats, .. } => {
                still_used("kind-asset", "many-threat-scenarios", threats)
            }
            E::DamageScenarioInUse { threats, .. } => {
                still_used("kind-damage-scenario", "many-threat-scenarios", threats)
            }
            E::ThreatHasAttackTree { .. } => {
                still_linked("kind-threat-scenario", "kind-attack-tree")
            }
            E::ThreatHasDirectFeasibility { .. } => {
                still_some("kind-threat-scenario", "part-direct-rating")
            }
            E::ThreatHasRiskTreatment { .. } => {
                still_some("kind-threat-scenario", "part-treatment")
            }
            E::ThreatHasGoal { .. } => still_linked("kind-threat-scenario", "kind-goal"),
            E::ThreatHasClaim { .. } => still_linked("kind-threat-scenario", "kind-claim"),
            E::ThreatHasScaling { .. } => still_some("kind-threat-scenario", "part-scaling"),
            E::ThreatHasRationale { .. } | E::DamageLinkHasRationale { .. } => {
                still_some("kind-threat-scenario", "part-rationale")
            }
            E::DamageHasRationale { .. } => still_some("kind-damage-scenario", "part-rationale"),
            E::ThreatNotApplicable(_) => of_kind("model-not-applicable", "kind-threat-scenario"),
            E::TreeNotApplicable(_) => of_kind("model-not-applicable", "kind-attack-tree"),
            E::DuplicateDamageLink { .. } => {
                already("kind-threat-scenario", "kind-damage-scenario")
            }
            E::DamageNotLinked { .. } => not_linked("kind-threat-scenario", "kind-damage-scenario"),
            E::TooManyDamageLinks { max, .. } => too_many("many-damage-scenarios", max),
            E::ThreatGoalAlreadyLinked { .. } => already("kind-threat-scenario", "kind-goal"),
            E::ThreatGoalNotLinked { .. } => not_linked("kind-threat-scenario", "kind-goal"),
            E::TooManyThreatGoals { max, .. } => too_many("many-goals", max),
            E::ThreatHasMultipleGoals { count, .. } => {
                Phrase::new("model-threat-many-goals").with("n", count)
            }
            E::CatalogRefNotFound { .. } => not_linked("kind-threat-scenario", "kind-catalog-ref"),
            E::DuplicateCatalogRef { .. } => already("kind-threat-scenario", "kind-catalog-ref"),
            E::TooManyCatalogRefs { max, .. } => too_many("many-catalog-refs", max),

            // Attack trees as a whole.
            E::AttackTreeInUse { threats, .. } => {
                still_used("kind-attack-tree", "many-threat-scenarios", threats)
            }
            E::AttackTreeExcludedByAssumption { assumptions, .. } => {
                still_used("kind-attack-tree", "many-assumptions", assumptions)
            }
            E::AttackTreeHasStepLinks { steps, .. } => {
                still_has("kind-attack-tree", "many-linked-steps", steps)
            }
            E::AttackTreeHasMitigations { mitigations, .. } => {
                still_has("kind-attack-tree", "many-mitigations", mitigations)
            }
            E::AttackTreeHasFactors { factors, .. } => {
                still_has("kind-attack-tree", "many-factor-ratings", factors)
            }

            // Controls, goals, claims and responsible parties.
            E::SecurityControlInUse { steps, .. } => {
                still_used("kind-control", "many-steps", steps)
            }
            E::SecurityControlInGoal { goals, .. } => {
                still_used("kind-control", "many-goals", goals)
            }
            E::SecurityControlHasTargets { targets, .. } => {
                still_has("kind-control", "many-targets", targets)
            }
            E::SecurityControlHasRules { rules, .. } => {
                still_has("kind-control", "many-control-rules", rules)
            }
            E::SecurityControlHasKind { .. } => still_some("kind-control", "part-preset"),
            E::SecurityControlHasBypass { .. } => still_some("kind-control", "part-bypass-tree"),
            E::DuplicateControlTarget { .. } => Phrase::new("model-control-applied"),
            E::ControlTargetNotLinked { .. } => Phrase::new("model-control-not-applied"),
            E::TooManyControlTargets { max, .. } => too_many("many-targets", max),
            E::TooManyControlRules { max, .. } => too_many("many-control-rules", max),
            E::CybersecurityGoalInUse { threats, .. } => {
                still_used("kind-goal", "many-threat-scenarios", threats)
            }
            E::CybersecurityClaimInUse { threats, .. } => {
                still_used("kind-claim", "many-threat-scenarios", threats)
            }
            E::CybersecurityGoalHasParties { parties, .. } => {
                still_has("kind-goal", "many-responsible", parties)
            }
            E::CybersecurityClaimHasParties { parties, .. } => {
                still_has("kind-claim", "many-responsible", parties)
            }
            E::CybersecurityClaimHasAssumptions { assumptions, .. } => {
                still_has("kind-claim", "many-assumptions", assumptions)
            }
            E::DuplicateGoalControl { .. } => already("kind-goal", "kind-control"),
            E::GoalControlNotLinked { .. } => not_linked("kind-goal", "kind-control"),
            E::TooManyGoalControls { max, .. } => too_many("many-controls", max),
            E::PartyInUse { goals, claims, .. } => Phrase::new("model-party-in-use")
                .with("goals", goals)
                .with("claims", claims),
            E::DuplicateGoalParty { .. } => already("kind-goal", "kind-party"),
            E::GoalPartyNotLinked { .. } => not_linked("kind-goal", "kind-party"),
            E::DuplicateClaimParty { .. } => already("kind-claim", "kind-party"),
            E::ClaimPartyNotLinked { .. } => not_linked("kind-claim", "kind-party"),
            E::TooManyGoalResponsible { max } | E::TooManyClaimResponsible { max } => {
                too_many("many-responsible", max)
            }

            // The project as a whole.
            E::ProjectCapacityExceeded { kind } => of_kind("model-project-full", kind_id(*kind)),
            E::MethodologyMismatch {
                expected,
                expected_version,
                found,
                found_version,
            } => Phrase::new("model-other-methodology")
                .with("expected", format!("{expected} v{expected_version}"))
                .with("found", format!("{found} v{found_version}")),
            _ => Phrase::new("model-other"),
        }
    }
}

impl Explain for SuggestionError {
    fn phrase(&self) -> Phrase {
        use SuggestionError as E;
        match self {
            E::EmptyOps => Phrase::new("suggestion-empty"),
            E::NothingToSuggest => Phrase::new("suggestion-nothing"),
            E::Outdated => Phrase::new("suggestion-outdated"),
            E::TooManyOps => too_many("many-changes", aegis_model::MAX_OPS_PER_SUGGESTION),
            E::EmptyTitle => Phrase::new("suggestion-no-title"),
            E::TitleTooLong => {
                Phrase::new("suggestion-title-too-long").with("max", aegis_model::MAX_NAME_CHARS)
            }
            E::TooManyCitations => too_many("many-citations", aegis_model::MAX_CITATIONS_PER_ITEM),
            E::InvalidCitationNote => Phrase::new("suggestion-citation-note")
                .with("max", aegis_model::MAX_CITATION_NOTE_CHARS),
            E::BranchCapacityExceeded => {
                too_many("many-suggestions", aegis_model::MAX_SUGGESTIONS_PER_BRANCH)
            }
            E::DuplicateSuggestion(_) => Phrase::new("suggestion-exists"),
            E::UnknownSuggestion(_) => Phrase::new("suggestion-gone"),
            E::Model(e) => e.phrase(),
        }
    }
}
