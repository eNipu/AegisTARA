//! What the user can ask for.
//!
//! [`Command`] is the whole interface between a UI and the session. Edits
//! name entities by their stable IDs (taken from the rows the view model
//! offered) and vocabulary by *positions* in the lists the view model
//! offered (a dropdown index), never by model internals; [`Edit::to_ops`]
//! resolves them against the methodology and builds the typed `Op`s.
//!
//! Removals cascade the links that would block them, in the same edit, so
//! one undo brings everything back: removing a damage scenario unlinks it
//! from its threats first, removing a control detaches it from its steps and
//! goals first, and so on. An asset that threats target is not removed:
//! the user decides what happens to those threats.

use std::collections::{BTreeMap, BTreeSet};

use aegis_model::{
    AssetId, AssumptionId, AttackTree, AttackType, AttackerType, AttrValue, ClaimId, ComponentId,
    ComponentPosition, ControlId, DamageId, DataFlowId, ElementId, ElementKind, FeasibilityFactor,
    FeasibilityLevel, GateKind, GoalId, InterfaceId, ItemRef, LinkTarget, NodeId, Op, Project,
    PropertySet, Provenance, RiskTreatment, SharedStepId, StepRef, StepTarget, ThreatId, TreeId,
    TreeRole, TrustBoundaryId, Vocabulary,
};

use crate::i18n::Language;
use crate::outline::{Block, OutlineError, ResolvedNote, parse_outline_annotated, resolve_notes};
use crate::pages::ProjectListKind;
use crate::phrase::Phrase;
use crate::view::Selection;

/// The treatment decisions, in the order the view offers them.
pub const TREATMENTS: [RiskTreatment; 4] = [
    RiskTreatment::Avoid,
    RiskTreatment::Reduce,
    RiskTreatment::Share,
    RiskTreatment::Retain,
];

/// The attack tree gate kinds, in the order the view offers them (`OR`, `AND`, `SEQ`).
pub const GATES: [GateKind; 3] = [GateKind::Or, GateKind::And, GateKind::SeqAnd];

/// Editable field of a glossary term or related document row (FND-11, FND-12).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProjectListField {
    /// The term name or document title.
    Name,
    /// Glossary term description (`description`).
    Description,
    /// Glossary Japanese translation (`ja`).
    Japanese,
    /// Related document identifier (`document-id`).
    DocumentId,
    /// Related document version (`version`).
    Version,
    /// Related document link (`link`).
    Link,
    /// Party role, as [`PartyKind::as_str`](aegis_model::PartyKind::as_str) writes it.
    Role,
    /// Whether a condition is present: `true` or `false`.
    Present,
}

/// Editable field of a verification record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerificationField {
    /// How the requirement was verified.
    Method,
    /// The outcome of the verification.
    Result,
}

impl VerificationField {
    fn definition(self) -> (&'static str, Vocabulary) {
        match self {
            Self::Method => ("method", Vocabulary::VerificationMethod),
            Self::Result => ("result", Vocabulary::VerificationResult),
        }
    }
}

/// A change to the project, as the UI states it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    /// Several edits as one: one undo step, and refused as a whole if any of
    /// them is (bulk edit, UI-04). Each is built against the project as it is
    /// before the batch, so an edit that needs another one of the batch first
    /// (removing an asset and the threats on it) is refused; remove those in
    /// the order the model needs.
    Batch(Vec<Edit>),
    /// Creates a requirement or verification record.
    AddRequirementRecord {
        /// The record kind.
        kind: ElementKind,
        /// The new record ID.
        id: ElementId,
        /// The record name.
        name: String,
    },
    /// Renames a requirement or verification record.
    RenameRequirementRecord {
        /// The expected record kind.
        kind: ElementKind,
        /// The record to rename.
        id: ElementId,
        /// The new name.
        name: String,
    },
    /// Removes a requirement or verification record and its links.
    RemoveRequirementRecord {
        /// The expected record kind.
        kind: ElementKind,
        /// The record to remove.
        id: ElementId,
    },
    /// Sets whether a requirement is allocated to the item.
    SetRequirementItemAllocation {
        /// The requirement to edit.
        id: ElementId,
        /// Whether it is allocated to the item.
        allocated: bool,
    },
    /// Sets a verification method or result. Blank values clear the field.
    SetVerificationField {
        /// The verification to edit.
        id: ElementId,
        /// The field to edit.
        field: VerificationField,
        /// The pack key or free text.
        value: String,
    },
    /// Links or unlinks a requirement or verification record.
    SetRequirementRecordLink {
        /// The expected source kind.
        kind: ElementKind,
        /// The source record.
        id: ElementId,
        /// The link target.
        target: LinkTarget,
        /// Whether to add the link.
        linked: bool,
    },
    /// Writes the findings of a security test as verification records: new
    /// ones, and the new results of those the project has (ADR 0080).
    RecordFindings(Vec<crate::findings::FindingRecord>),
    // ---- descriptions and notes ----
    /// Sets the description of an element, or the notes of the project
    /// ([`ElementRef::Project`]). Empty text clears it.
    SetDescription {
        /// What the text belongs to.
        target: aegis_model::ElementRef,
        /// The text; line breaks are normalized to `\n`.
        text: String,
    },
    /// Sets or clears one translation of a description (FND-04).
    SetDescriptionTranslation {
        /// What the description belongs to.
        target: aegis_model::ElementRef,
        /// The language tag of the translation.
        lang: String,
        /// The translated text; empty clears it.
        text: String,
    },
    /// Replaces an element's references to items in other tools (TRC-01).
    /// An empty list clears them; text is trimmed.
    SetExternalRefs {
        /// The element, or the project itself.
        target: aegis_model::ElementRef,
        /// The new list.
        refs: Vec<aegis_model::ExternalRef>,
    },
    /// Makes or confirms the trace link from one element to another with the
    /// relation `kind` (TRC-02), against the source as it is now; `None`
    /// removes the link.
    SetTraceLink {
        /// The source.
        from: aegis_model::ElementRef,
        /// The target.
        to: aegis_model::ElementRef,
        /// The relation key, or `None`.
        kind: Option<String>,
    },
    /// Sets the languages the project keeps translations in; empty makes
    /// it single-language. Tags are trimmed.
    SetProjectLanguages {
        /// The language tags, in display order.
        langs: Vec<String>,
    },

    // ---- attack tree steps ----
    /// Sets or clears the direct feasibility rating of a step.
    SetStepFeasibility {
        /// Tree.
        tree: TreeId,
        /// Step node.
        node: NodeId,
        /// Position in the feasibility levels, or `None` for unrated.
        level: Option<usize>,
    },
    /// Sets or clears what a step goes through (CFG-01).
    SetStepVia {
        /// Tree.
        tree: TreeId,
        /// Step node.
        node: NodeId,
        /// A component or an interface, or `None` for nothing.
        via: Option<ItemRef>,
    },
    /// Sets or clears the attack type of a step (CFG-02).
    SetStepAttackType {
        /// Tree.
        tree: TreeId,
        /// Step node.
        node: NodeId,
        /// Position in the methodology's attack types, or `None`.
        attack_type: Option<usize>,
    },
    /// Sets or clears the attacker type of a step.
    SetStepAttackerType {
        /// Tree.
        tree: TreeId,
        /// Step node.
        node: NodeId,
        /// Position in the methodology's attacker types, or `None`.
        attacker_type: Option<usize>,
    },
    /// Sets or clears one attack potential factor of a step.
    SetStepFactor {
        /// Tree.
        tree: TreeId,
        /// Step node.
        node: NodeId,
        /// Position in the methodology's factors.
        factor: usize,
        /// Position in that factor's levels, or `None` for unrated.
        level: Option<usize>,
    },
    /// Attaches a control to a step with a residual feasibility cap, changes
    /// the cap, or detaches it (`None`).
    SetStepMitigation {
        /// Tree.
        tree: TreeId,
        /// Step node.
        node: NodeId,
        /// The control.
        control: ControlId,
        /// Position in the feasibility levels, or `None` to detach.
        level: Option<usize>,
    },

    // ---- shared attack-tree steps ----
    /// Adds an unrated reusable step.
    AddSharedStep {
        /// New ID.
        id: SharedStepId,
        /// Name.
        name: String,
    },
    /// Renames a reusable step.
    RenameSharedStep {
        /// The shared step.
        shared_step: SharedStepId,
        /// New name.
        name: String,
    },
    /// Removes a shared step after copying its ratings to every user.
    RemoveSharedStep {
        /// The shared step.
        shared_step: SharedStepId,
    },
    /// Links an unrated tree step to a shared step.
    UseSharedStep {
        /// Tree.
        tree: TreeId,
        /// Step node.
        node: NodeId,
        /// The shared step.
        shared_step: SharedStepId,
    },
    /// Copies a shared step's ratings onto a tree step and unlinks it.
    UnuseSharedStep {
        /// Tree.
        tree: TreeId,
        /// Step node.
        node: NodeId,
    },
    /// Sets or clears a shared step's feasibility.
    SetSharedStepFeasibility {
        /// The shared step.
        shared_step: SharedStepId,
        /// Feasibility level, or `None` for unrated.
        level: Option<FeasibilityLevel>,
    },
    /// Sets or clears one factor of a shared step.
    SetSharedStepFactor {
        /// The shared step.
        shared_step: SharedStepId,
        /// Factor.
        factor: FeasibilityFactor,
        /// Factor level, or `None` for unrated.
        level: Option<aegis_model::FactorLevel>,
    },
    /// Sets or clears what a shared step goes through.
    SetSharedStepVia {
        /// The shared step.
        shared_step: SharedStepId,
        /// A component or interface, or `None`.
        via: Option<ItemRef>,
    },
    /// Sets or clears a shared step's attack type.
    SetSharedStepAttackType {
        /// The shared step.
        shared_step: SharedStepId,
        /// Attack type, or `None`.
        attack_type: Option<AttackType>,
    },
    /// Sets or clears a shared step's attacker type.
    SetSharedStepAttackerType {
        /// The shared step.
        shared_step: SharedStepId,
        /// Attacker type, or `None`.
        attacker_type: Option<AttackerType>,
    },
    /// Moves a tree step's ratings into a new shared step and links it.
    MakeShared {
        /// Tree.
        tree: TreeId,
        /// Step node.
        node: NodeId,
        /// New shared step ID.
        id: SharedStepId,
    },
    /// Extracts a selected node and its reachable descendants into a new
    /// fragment and replaces the selection with a reference to it.
    MakeSharedFragment {
        /// Source tree.
        tree: TreeId,
        /// Selected node whose reachable subtree is extracted.
        node: NodeId,
        /// New fragment tree ID.
        id: TreeId,
    },
    /// Unshares a linked shared step or materializes a fragment reference into
    /// its tree and unlinks it.
    Unshare {
        /// Tree.
        tree: TreeId,
        /// Step node.
        node: NodeId,
    },

    // ---- assets ----
    /// Adds an asset with the properties at these positions.
    AddAsset {
        /// New ID.
        id: AssetId,
        /// Name.
        name: String,
        /// Positions in the methodology's properties.
        properties: Vec<usize>,
    },
    /// Renames an asset.
    RenameAsset {
        /// The asset.
        asset: AssetId,
        /// New name.
        name: String,
    },
    /// Turns one security property of an asset on or off.
    SetAssetProperty {
        /// The asset.
        asset: AssetId,
        /// Position in the methodology's properties.
        property: usize,
        /// On or off.
        on: bool,
    },
    /// Replaces an asset's security properties in one step (must be non-empty).
    SetAssetProperties {
        /// The asset.
        asset: AssetId,
        /// Positions in the methodology's properties.
        properties: Vec<usize>,
    },
    /// Binds an asset to a component in the item definition, or unbinds it.
    SetAssetComponent {
        /// The asset.
        asset: AssetId,
        /// The component, or `None`.
        component: Option<ComponentId>,
    },
    /// Removes an asset that no threat targets.
    RemoveAsset {
        /// The asset.
        asset: AssetId,
    },
    /// Adds an asset bound to a component (row-action context, UI-09).
    AddAssetBound {
        /// New ID.
        id: AssetId,
        /// Name.
        name: String,
        /// Positions in the methodology's properties.
        properties: Vec<usize>,
        /// The component to bind it to.
        component: ComponentId,
    },

    // ---- item definition (job 074) ----
    /// Adds a component to the item definition.
    AddComponent {
        /// New ID.
        id: ComponentId,
        /// Name.
        name: String,
        /// Optional parent component.
        parent: Option<ComponentId>,
    },
    /// Renames a component.
    RenameComponent {
        /// The component.
        component: ComponentId,
        /// New name.
        name: String,
    },
    /// Sets or clears the parent component of a component.
    SetComponentParent {
        /// The component.
        component: ComponentId,
        /// Parent component, or `None`.
        parent: Option<ComponentId>,
    },
    /// Removes a component, unbinding children, assets, trust boundaries,
    /// interfaces, and their data flows first.
    RemoveComponent {
        /// The component.
        component: ComponentId,
    },
    /// Sets, replaces, or clears a component's saved diagram position.
    SetComponentPosition {
        /// The component.
        component: ComponentId,
        /// Diagram origin in whole schematic pixels, or `None` for automatic.
        position: Option<ComponentPosition>,
    },
    /// Clears the saved diagram positions of several components at once.
    ResetComponentPositions {
        /// The components.
        components: Vec<ComponentId>,
    },
    // ---- systems (job 119) ----
    /// Adds a system.
    AddSystem {
        /// New ID.
        id: ElementId,
        /// Name.
        name: String,
    },
    /// Renames a system.
    RenameSystem {
        /// The system.
        system: ElementId,
        /// New name.
        name: String,
    },
    /// Removes a system. Its components are taken out first and its links
    /// removed; no other element is removed.
    RemoveSystem {
        /// The system.
        system: ElementId,
    },
    /// Puts components in a system, or in none (`None`). A component that
    /// has a parent is skipped: it follows its parent.
    MoveToSystem {
        /// The components, in the order to move them.
        components: Vec<ComponentId>,
        /// The system, or `None` for no system.
        system: Option<ElementId>,
    },
    /// Links a project-level damage scenario, control, goal or claim to a
    /// system (210a). The model checks the target.
    LinkToSystem {
        /// The system.
        system: ElementId,
        /// What it uses.
        target: aegis_model::LinkTarget,
    },
    /// Unlinks a damage scenario, control, goal or claim from a system.
    UnlinkFromSystem {
        /// The system.
        system: ElementId,
        /// The linked target.
        target: aegis_model::LinkTarget,
    },
    /// Marks a system External (context only) or Internal (210b).
    SetSystemKind {
        /// The system.
        system: ElementId,
        /// `true` for External, `false` for Internal (no attribute).
        external: bool,
    },
    /// Adds an interface on a component.
    AddInterface {
        /// New ID.
        id: InterfaceId,
        /// Name.
        name: String,
        /// Owning component.
        component: ComponentId,
        /// Position in the methodology's interface kinds.
        kind: usize,
    },
    /// Renames an interface.
    RenameInterface {
        /// The interface.
        interface: InterfaceId,
        /// New name.
        name: String,
    },
    /// Changes an interface's kind.
    SetInterfaceKind {
        /// The interface.
        interface: InterfaceId,
        /// Position in the methodology's interface kinds.
        kind: usize,
    },
    /// Removes an interface, removing its data flows first.
    RemoveInterface {
        /// The interface.
        interface: InterfaceId,
    },
    /// Adds a data flow between two components.
    AddDataFlow {
        /// New ID.
        id: DataFlowId,
        /// Name.
        name: String,
        /// Source component.
        from: ComponentId,
        /// Destination component.
        to: ComponentId,
        /// Optional interface on `from` or `to` over which the flow travels.
        interface: Option<InterfaceId>,
    },
    /// Renames a data flow.
    RenameDataFlow {
        /// The data flow.
        data_flow: DataFlowId,
        /// New name.
        name: String,
    },
    /// Sets or clears the interface over which a data flow travels.
    SetDataFlowInterface {
        /// The data flow.
        data_flow: DataFlowId,
        /// The interface on `from` or `to`, or `None`.
        interface: Option<InterfaceId>,
    },
    /// Removes a data flow.
    RemoveDataFlow {
        /// The data flow.
        data_flow: DataFlowId,
    },
    /// Adds a trust boundary.
    AddTrustBoundary {
        /// New ID.
        id: TrustBoundaryId,
        /// Name.
        name: String,
    },
    /// Renames a trust boundary.
    RenameTrustBoundary {
        /// The trust boundary.
        boundary: TrustBoundaryId,
        /// New name.
        name: String,
    },
    /// Adds or removes a component as a member of a trust boundary.
    SetTrustBoundaryMember {
        /// The trust boundary.
        boundary: TrustBoundaryId,
        /// The component.
        component: ComponentId,
        /// Member or not.
        member: bool,
    },
    /// Removes a trust boundary.
    RemoveTrustBoundary {
        /// The trust boundary.
        boundary: TrustBoundaryId,
    },

    // ---- item editor (job 195) ----
    /// Adds a top-level component straight into a system (one undo step).
    AddSystemComponent {
        /// New ID.
        id: ComponentId,
        /// Name.
        name: String,
        /// The system the component belongs to, or `None` for no system.
        system: Option<ElementId>,
    },
    /// Adds a trust boundary with its members (one undo step). The list is
    /// deduplicated in the given order; an empty list makes a boundary with no
    /// member.
    AddTrustBoundaryAround {
        /// New ID.
        id: TrustBoundaryId,
        /// Name.
        name: String,
        /// The member components.
        components: Vec<ComponentId>,
    },
    /// Adds a function, linked to a component when one is given.
    AddFunction {
        /// New ID.
        id: ElementId,
        /// Name.
        name: String,
        /// The component the function is linked to.
        component: Option<ComponentId>,
    },
    /// Renames a function.
    RenameFunction {
        /// The function.
        function: ElementId,
        /// New name.
        name: String,
    },
    /// Removes a function with its attributes, links and description.
    RemoveFunction {
        /// The function.
        function: ElementId,
    },
    /// Adds a glossary term or related document row (FND-11, FND-12).
    AddProjectListRow {
        /// Which list the row belongs to.
        list: ProjectListKind,
        /// New ID.
        id: ElementId,
        /// Term name or document title.
        name: String,
    },
    /// Updates one field of a glossary term or related document row.
    SetProjectListField {
        /// Which list the row belongs to.
        list: ProjectListKind,
        /// The row.
        id: ElementId,
        /// Which field to change.
        field: ProjectListField,
        /// New text; blank clears optional fields.
        text: String,
    },
    /// Removes a glossary term or related document row with its attributes.
    RemoveProjectListRow {
        /// Which list the row belongs to.
        list: ProjectListKind,
        /// The row.
        id: ElementId,
    },

    // ---- damage scenarios ----
    /// Adds an unrated damage scenario.
    AddDamage {
        /// New ID.
        id: DamageId,
        /// Name.
        name: String,
    },
    /// Renames a damage scenario.
    RenameDamage {
        /// The damage scenario.
        damage: DamageId,
        /// New name.
        name: String,
    },
    /// Sets or clears one impact rating.
    SetImpact {
        /// The damage scenario.
        damage: DamageId,
        /// Position in the impact categories.
        category: usize,
        /// Position in that category's levels, or `None` for unrated.
        level: Option<usize>,
    },
    /// Removes a damage scenario, unlinking it from its threats first.
    RemoveDamage {
        /// The damage scenario.
        damage: DamageId,
    },

    // ---- threat scenarios ----
    /// Adds a threat scenario on an asset.
    AddThreat {
        /// New ID.
        id: ThreatId,
        /// Name.
        name: String,
        /// The asset it targets.
        asset: AssetId,
        /// Position in the threat categories.
        category: usize,
    },
    /// Adds a threat scenario that leads to a damage scenario (UI-09).
    AddThreatLeading {
        /// New ID.
        id: ThreatId,
        /// Name.
        name: String,
        /// The asset it targets.
        asset: AssetId,
        /// Position in the threat categories.
        category: usize,
        /// The damage scenario it leads to.
        damage: DamageId,
    },
    /// Renames a threat scenario.
    RenameThreat {
        /// The threat.
        threat: ThreatId,
        /// The new name.
        name: String,
    },
    /// Changes a threat's category.
    SetThreatCategory {
        /// The threat.
        threat: ThreatId,
        /// Position in the threat categories.
        category: usize,
    },
    /// Links or unlinks a damage scenario.
    LinkDamage {
        /// The threat.
        threat: ThreatId,
        /// The damage scenario.
        damage: DamageId,
        /// Link or unlink.
        linked: bool,
    },
    /// Adds a catalog reference (for example UN R155 Annex 5 `4.1`).
    AddCatalogRef {
        /// The threat.
        threat: ThreatId,
        /// Position in the catalog schemes.
        scheme: usize,
        /// The reference text.
        text: String,
    },
    /// Removes the catalog reference at a position in the threat's list.
    RemoveCatalogRef {
        /// The threat.
        threat: ThreatId,
        /// Position in the threat's catalog refs.
        index: usize,
    },
    /// Sets or clears the direct feasibility rating of a threat.
    SetThreatFeasibility {
        /// The threat.
        threat: ThreatId,
        /// Position in the feasibility levels, or `None`.
        level: Option<usize>,
    },
    /// Links an attack tree to a threat, or unlinks it.
    SetThreatTree {
        /// The threat.
        threat: ThreatId,
        /// The tree, or `None`.
        tree: Option<TreeId>,
    },
    /// Adds a misuse case (FND-13).
    AddMisuseCase {
        /// Stable element ID.
        id: ElementId,
        /// Display name.
        name: String,
    },
    /// Renames a misuse case (FND-13).
    RenameMisuseCase {
        /// The misuse case.
        id: ElementId,
        /// New display name.
        name: String,
    },
    /// Sets or clears the description attribute on a misuse case (FND-13).
    SetMisuseCaseDescription {
        /// The misuse case.
        id: ElementId,
        /// Description text; blank clears the attribute.
        text: String,
    },
    /// Removes a misuse case after clearing its attributes and outgoing links (FND-13).
    RemoveMisuseCase {
        /// The misuse case.
        id: ElementId,
    },
    /// Links or unlinks a misuse case and a threat scenario (FND-13).
    SetMisuseCaseThreatLink {
        /// The misuse case.
        id: ElementId,
        /// The threat scenario.
        threat: ThreatId,
        /// `true` to link, `false` to unlink.
        linked: bool,
    },
    /// Sets or clears the treatment decision.
    SetTreatment {
        /// The threat.
        threat: ThreatId,
        /// Position in [`TREATMENTS`], or `None`.
        treatment: Option<usize>,
    },
    /// Links a cybersecurity goal to a threat, or unlinks it.
    SetThreatGoal {
        /// The threat.
        threat: ThreatId,
        /// The goal, or `None`.
        goal: Option<GoalId>,
    },
    /// Links a cybersecurity goal to a threat scenario (FND-14).
    LinkThreatGoal {
        /// The threat.
        threat: ThreatId,
        /// The goal to link.
        goal: GoalId,
    },
    /// Unlinks a cybersecurity goal from a threat scenario (FND-14).
    UnlinkThreatGoal {
        /// The threat.
        threat: ThreatId,
        /// The goal to unlink.
        goal: GoalId,
    },
    /// Links a cybersecurity claim to a threat, or unlinks it.
    SetThreatClaim {
        /// The threat.
        threat: ThreatId,
        /// The claim, or `None`.
        claim: Option<ClaimId>,
    },
    /// Rates whether a threat scales to many vehicles (FND-10), with the
    /// reasoning; `None` is not rated.
    SetThreatScaling {
        /// The threat.
        threat: ThreatId,
        /// Whether it scales, or `None`.
        scales: Option<bool>,
        /// Why; may be empty.
        reason: String,
    },
    /// Sets why a damage scenario's impact is rated as it is (FND-09).
    SetImpactRationale {
        /// The damage scenario.
        damage: DamageId,
        /// The rationale; empty clears it.
        text: String,
    },
    /// Sets why a threat's direct feasibility is rated as it is (FND-09).
    SetFeasibilityRationale {
        /// The threat.
        threat: ThreatId,
        /// The rationale; empty clears it.
        text: String,
    },
    /// Sets why a threat is linked to a damage scenario (FND-09).
    SetDamageLinkRationale {
        /// The threat.
        threat: ThreatId,
        /// The damage scenario already linked to the threat.
        damage: DamageId,
        /// The rationale; empty clears it.
        text: String,
    },
    /// Removes a threat scenario, clearing what blocks the removal first
    /// (tree link, ratings, treatment, goal, claim).
    RemoveThreat {
        /// The threat.
        threat: ThreatId,
    },

    // ---- attack trees ----
    /// Creates a tree with one OR gate, optionally linked to a threat.
    NewTree {
        /// New ID.
        id: TreeId,
        /// Text of the root gate.
        root: String,
        /// The threat to link it to.
        threat: Option<ThreatId>,
    },
    /// Creates a standalone reusable OR-root fragment.
    NewFragment {
        /// New ID.
        id: TreeId,
        /// Text of the root gate.
        root: String,
    },
    /// Links an unrated, unshared leaf to a fragment.
    UseFragment {
        /// Using tree.
        tree: TreeId,
        /// Leaf node.
        node: NodeId,
        /// Target fragment.
        fragment: TreeId,
    },
    /// Explicitly detaches a fragment, leaving an unrated leaf.
    UnuseFragment {
        /// Using tree.
        tree: TreeId,
        /// Leaf node.
        node: NodeId,
    },
    /// Renames a fragment's root without changing its role or links.
    RenameFragment {
        /// Fragment tree.
        tree: TreeId,
        /// New root name.
        name: String,
    },
    /// Replaces a tree's structure with an outline (see [`crate::outline`]).
    /// Nodes that keep their text keep their ratings, factors and controls.
    ReplaceTree {
        /// The tree.
        tree: TreeId,
        /// The outline.
        outline: String,
    },
    /// Removes a tree, unlinking threats and clearing factors and controls
    /// first.
    RemoveTree {
        /// The tree.
        tree: TreeId,
    },
    /// Renames a single node (root, intermediate gate or leaf step) in place,
    /// keeping its identity, children, ratings, factors and controls.
    RenameTreeNode {
        /// The tree.
        tree: TreeId,
        /// The node to rename.
        node: NodeId,
        /// New text.
        label: String,
    },
    /// Changes a gate node's logic (`OR`, `AND` or `SEQ`) in place, keeping
    /// its identity and children.
    SetTreeNodeGate {
        /// The tree.
        tree: TreeId,
        /// The gate node.
        node: NodeId,
        /// New gate kind.
        gate: GateKind,
    },
    /// Expands an attack tree at the end of `parent`: appends a new step
    /// (`gate: None`) or gate (`gate: Some(kind)`) as the last child of
    /// `parent`. If `parent` is currently a leaf step, `parent` is converted
    /// into an `OR` gate in place and `id` is added under it.
    AddTreeChild {
        /// The tree.
        tree: TreeId,
        /// The parent gate (or leaf step to expand into a gate).
        parent: NodeId,
        /// New child node ID.
        id: NodeId,
        /// `None` for a step, `Some(kind)` for a gate.
        gate: Option<GateKind>,
        /// Child text.
        label: String,
    },
    /// Branches a leaf step `node` into a gate of kind `gate` at its current
    /// position and creates a child step `id` under it, transferring any
    /// existing feasibility rating, attack-potential factors, security
    /// controls and review mark from `node` onto `id`.
    BranchStepToGate {
        /// The tree.
        tree: TreeId,
        /// The step node to convert into a gate.
        node: NodeId,
        /// New child step ID.
        id: NodeId,
        /// Gate kind for `node`.
        gate: GateKind,
        /// Text for the new child step `id`.
        child_label: String,
    },
    /// Expands an attack tree at an intermediate point by inserting a new gate
    /// `id` at `node`: for a non-root node, `id` takes `node`'s slot under its
    /// owner and wraps `node` (and its subtree) as `id`'s child; for the root
    /// gate, `id` wraps all of the root gate's current children under `id`.
    InsertParentGate {
        /// The tree.
        tree: TreeId,
        /// The node to wrap under the new intermediate gate.
        node: NodeId,
        /// New intermediate gate ID.
        id: NodeId,
        /// Gate kind for `id`.
        gate: GateKind,
        /// Text for the new intermediate gate `id`.
        label: String,
    },
    /// Adds a sibling step (`gate: None`) or gate (`gate: Some(kind)`) right
    /// after `node` under `node`'s owner gate.
    AddSiblingNode {
        /// The tree.
        tree: TreeId,
        /// Existing non-root node whose owner receives the new sibling.
        node: NodeId,
        /// New sibling node ID.
        id: NodeId,
        /// `None` for a step, `Some(kind)` for a gate.
        gate: Option<GateKind>,
        /// Text for the new sibling.
        label: String,
    },
    /// Moves a non-root node up (`delta = -1`) or down (`delta = 1`) among its
    /// owner gate's children.
    MoveTreeNode {
        /// The tree.
        tree: TreeId,
        /// The node to reorder.
        node: NodeId,
        /// Relative offset (`-1` or `+1`).
        delta: isize,
    },
    /// Removes a non-root node and any descendants reachable only through it
    /// (clearing step ratings, factors and controls first). Shared descendants
    /// that remain reachable via another gate are preserved.
    RemoveTreeNode {
        /// The tree.
        tree: TreeId,
        /// The node to remove.
        node: NodeId,
    },

    /// Copies a library item into the project (see [`crate::library`]).
    InsertLibraryItem {
        /// The pack.
        pack: std::sync::Arc<aegis_model::library::LibraryPack>,
        /// Position of the item in the pack.
        item: usize,
        /// Where it goes.
        mode: crate::library::InsertMode,
        /// Ratings and sharing.
        options: crate::library::InsertOptions,
    },
    /// Makes a system from a library system template (job 211).
    DeriveSystem {
        /// The pack.
        pack: std::sync::Arc<aegis_model::library::LibraryPack>,
        /// Position of the template in the pack.
        item: usize,
        /// New system ID.
        id: ElementId,
        /// Name of the system.
        name: String,
        /// The language of the notes on the conditions it makes.
        language: Language,
    },
    /// Materializes a template in an existing system without a base.
    DeriveIntoSystem {
        /// The pack.
        pack: std::sync::Arc<aegis_model::library::LibraryPack>,
        /// Position of the template in the pack.
        item: usize,
        /// Existing system ID.
        system: ElementId,
        /// The language of the notes on the conditions it makes.
        language: Language,
    },
    /// Ends inheritance while keeping the system's materialized records.
    DetachBase {
        /// Attached system ID.
        system: ElementId,
    },
    /// Sets one field of a part made from a template back to its base value (job 212).
    ResetToBase {
        /// The base link.
        link: ElementId,
        /// The field to reset.
        field: crate::base::BaseField,
    },
    /// Recreates a removed base part at its system's pinned version.
    ReaddBasePart {
        /// The exact pinned library pack.
        pack: std::sync::Arc<aegis_model::library::LibraryPack>,
        /// The missing target's base link.
        link: ElementId,
        /// The language of the note on a tree it makes again.
        language: Language,
    },
    /// Removes an added leaf step from an inherited tree.
    ResetOwnTreeStep {
        /// The inherited tree.
        tree: TreeId,
        /// The local leaf.
        node: NodeId,
    },
    /// Applies the Base changed review of a system against a newer template
    /// version (job 212); `take_base` has one entry per review row.
    ApplyBaseReview {
        /// The pack with the newer version.
        pack: std::sync::Arc<aegis_model::library::LibraryPack>,
        /// The system.
        system: ElementId,
        /// Per row: take the new base value of a conflict.
        take_base: Vec<bool>,
        /// The language of the notes on the conditions it makes.
        language: Language,
    },
    /// Says a person has checked a rating that came from the library.
    MarkReviewed {
        /// The tree.
        tree: TreeId,
        /// The step.
        node: NodeId,
    },

    // ---- controls, goals, claims ----
    /// Adds a security control.
    AddControl {
        /// New ID.
        id: ControlId,
        /// Name.
        name: String,
    },
    /// Renames a security control.
    RenameControl {
        /// The control.
        control: ControlId,
        /// New name.
        name: String,
    },
    /// Sets the lifecycle status of a security control (CFG-10, D28).
    SetControlStatus {
        /// The control.
        control: ControlId,
        /// New lifecycle status (`Implemented`, `Planned`, or `Off`).
        status: aegis_model::ControlStatus,
    },
    /// Sets or clears a security control's bypass fragment tree.
    SetControlBypass {
        /// The control.
        control: ControlId,
        /// Fragment tree ID, or `None` to clear.
        tree: Option<TreeId>,
    },
    /// Copies a selected tree or subtree into a new fragment and links it as
    /// `control`'s bypass tree in one undo step.
    CreateBypassFromSelection {
        /// The control.
        control: ControlId,
        /// Selected tree or node whose reachable subtree is copied.
        source: Selection,
        /// New fragment tree ID.
        id: TreeId,
    },
    /// Applies a security control to a component or an interface (CFG-03).
    ApplyControl {
        /// The control.
        control: ControlId,
        /// The component or interface.
        target: ItemRef,
    },
    /// Unapplies a security control from a component or an interface (CFG-03).
    UnapplyControl {
        /// The control.
        control: ControlId,
        /// The component or interface.
        target: ItemRef,
    },
    /// Sets or clears a control's attack-type feasibility ceiling rule (CFG-03).
    SetControlRule {
        /// The control.
        control: ControlId,
        /// Position in the methodology's attack types.
        attack_type: usize,
        /// Position in the methodology's feasibility levels, or `None` to remove.
        level: Option<usize>,
    },
    /// Creates a custom security control with initial rules and applies it to
    /// `target` in one undo step (CFG-03, CFG-05).
    AddCustomSetting {
        /// New control ID.
        id: ControlId,
        /// Control name.
        name: String,
        /// Target component or interface.
        target: ItemRef,
        /// `(attack_type_position, feasibility_level_position)` rules.
        rules: Vec<(usize, usize)>,
    },
    /// Creates a security control from a pack preset, copies the preset's
    /// rules into it and applies it to `target`, in one undo step (CFG-06).
    AddPresetSetting {
        /// New control ID.
        id: ControlId,
        /// Position in the methodology's control kinds.
        kind: usize,
        /// Control name: the preset's label in the user's language.
        name: String,
        /// Target component or interface.
        target: ItemRef,
    },
    /// Sets a preset-based control's rules back to the pack's values, in one
    /// undo step (CFG-06). No ops when the control has no preset or its rules
    /// already equal the preset's.
    UsePackValues {
        /// The control.
        control: ControlId,
    },
    /// Removes a control, detaching it from steps, targets, rules, and goals first.
    RemoveControl {
        /// The control.
        control: ControlId,
    },
    /// Adds a cybersecurity goal.
    AddGoal {
        /// New ID.
        id: GoalId,
        /// Name.
        name: String,
    },
    /// Adds a goal linked to a security control (row-action context, UI-09).
    AddGoalFor {
        /// New ID.
        id: GoalId,
        /// Name.
        name: String,
        /// The security control to link it to.
        control: ControlId,
    },
    /// Renames a cybersecurity goal.
    RenameGoal {
        /// The goal.
        goal: GoalId,
        /// New name.
        name: String,
    },
    /// Links or unlinks a control on a goal.
    LinkGoalControl {
        /// The goal.
        goal: GoalId,
        /// The control.
        control: ControlId,
        /// Link or unlink.
        linked: bool,
    },
    /// Adds a party that can be responsible for goals and claims.
    AddParty {
        /// New ID.
        id: aegis_model::PartyId,
        /// Name.
        name: String,
        /// Role.
        kind: aegis_model::PartyKind,
    },
    /// Renames a party.
    RenameParty {
        /// The party.
        party: aegis_model::PartyId,
        /// New name.
        name: String,
    },
    /// Changes the role of a party.
    SetPartyKind {
        /// The party.
        party: aegis_model::PartyId,
        /// New role.
        kind: aegis_model::PartyKind,
    },
    /// Removes a party, unlisting it from goals and claims first, as one
    /// undo step.
    RemoveParty {
        /// The party.
        party: aegis_model::PartyId,
    },
    /// Lists or unlists a party as responsible for a goal.
    LinkGoalParty {
        /// The goal.
        goal: GoalId,
        /// The party.
        party: aegis_model::PartyId,
        /// Link or unlink.
        linked: bool,
    },
    /// Lists or unlists a party as responsible for a claim.
    LinkClaimParty {
        /// The claim.
        claim: ClaimId,
        /// The party.
        party: aegis_model::PartyId,
        /// Link or unlink.
        linked: bool,
    },
    /// Adds a condition to the project's configuration (job 135).
    AddCondition {
        /// New ID.
        id: aegis_model::ConditionId,
        /// Name.
        name: String,
    },
    /// Renames a condition.
    RenameCondition {
        /// The condition.
        condition: aegis_model::ConditionId,
        /// New name.
        name: String,
    },
    /// Switches whether a condition is present in the project.
    SetConditionPresent {
        /// The condition.
        condition: aegis_model::ConditionId,
        /// Whether the condition is present.
        present: bool,
    },
    /// Makes an element need a condition, or stop needing it (APL-01).
    SetConditionLink {
        /// The asset, component, interface, threat, tree, goal or claim.
        element: aegis_model::ElementRef,
        /// The condition.
        condition: aegis_model::ConditionId,
        /// Need or not.
        linked: bool,
    },
    /// Makes an attack step need a condition, or stop needing it.
    SetStepConditionLink {
        /// The tree.
        tree: TreeId,
        /// The step.
        node: NodeId,
        /// The condition.
        condition: aegis_model::ConditionId,
        /// Need or not.
        linked: bool,
    },
    /// Removes a condition, unneeding it everywhere first, as one undo step.
    RemoveCondition {
        /// The condition.
        condition: aegis_model::ConditionId,
    },
    /// Removes a goal, unlinking it from threats first.
    RemoveGoal {
        /// The goal.
        goal: GoalId,
    },
    /// Adds a cybersecurity claim.
    AddClaim {
        /// New ID.
        id: ClaimId,
        /// Statement.
        name: String,
    },
    /// Adds a cybersecurity claim linked to an assumption (UI-08).
    AddClaimFor {
        /// New ID.
        id: ClaimId,
        /// Statement.
        name: String,
        /// The assumption it references.
        assumption: AssumptionId,
    },
    /// Renames a cybersecurity claim.
    RenameClaim {
        /// The claim.
        claim: ClaimId,
        /// New statement.
        name: String,
    },
    /// Removes a claim, unlinking it from threats first.
    RemoveClaim {
        /// The claim.
        claim: ClaimId,
    },
    /// Adds an assumption (`holds` sets initial state).
    AddAssumption {
        id: AssumptionId,
        name: String,
        holds: bool,
    },
    /// Renames an assumption.
    RenameAssumption {
        assumption: AssumptionId,
        name: String,
    },
    /// Switches whether an assumption holds.
    SetAssumptionHolds {
        assumption: AssumptionId,
        holds: bool,
    },
    /// Removes an assumption, unlinking claims and clearing exclusions first.
    RemoveAssumption { assumption: AssumptionId },
    /// Adds or removes an excluded tree or step on an assumption.
    SetAssumptionExclude {
        assumption: AssumptionId,
        target: Selection,
        excluded: bool,
    },
    /// Links or unlinks an assumption on a cybersecurity claim.
    LinkClaimAssumption {
        claim: ClaimId,
        assumption: AssumptionId,
        linked: bool,
    },

    /// Sets the project-wide attacker profile filter.
    SetAttackFilter {
        /// The new attacker profile filter.
        filter: aegis_model::AttackFilter,
    },

    // ---- duplication (UI-09.2, UI-09.4) ----
    /// Duplicates an element, cloning its own scalar fields with a fresh id
    /// and the name with the given suffix after it ("copy" in English). Cross-links (members, damages, controls,
    /// catalog refs, steps) are not cloned.
    DuplicateComponent {
        /// New ID.
        id: ComponentId,
        /// The component to copy.
        source: ComponentId,
        /// Word put after the name of the copy, in the user's language.
        suffix: String,
    },
    /// Duplicates an interface.
    DuplicateInterface {
        /// New ID.
        id: InterfaceId,
        /// The interface to copy.
        source: InterfaceId,
        /// Word put after the name of the copy, in the user's language.
        suffix: String,
    },
    /// Duplicates a data flow.
    DuplicateDataFlow {
        /// New ID.
        id: DataFlowId,
        /// The data flow to copy.
        source: DataFlowId,
        /// Word put after the name of the copy, in the user's language.
        suffix: String,
    },
    /// Duplicates a trust boundary (members are not copied).
    DuplicateTrustBoundary {
        /// New ID.
        id: TrustBoundaryId,
        /// The trust boundary to copy.
        source: TrustBoundaryId,
        /// Word put after the name of the copy, in the user's language.
        suffix: String,
    },
    /// Duplicates an asset (its component binding is not copied).
    DuplicateAsset {
        /// New ID.
        id: AssetId,
        /// The asset to copy.
        source: AssetId,
        /// Word put after the name of the copy, in the user's language.
        suffix: String,
    },
    /// Duplicates a damage scenario (its rated impacts are copied).
    DuplicateDamage {
        /// New ID.
        id: DamageId,
        /// The damage scenario to copy.
        source: DamageId,
        /// Word put after the name of the copy, in the user's language.
        suffix: String,
    },
    /// Duplicates a threat scenario (damages and catalog refs are not copied).
    DuplicateThreat {
        /// New ID.
        id: ThreatId,
        /// The threat scenario to copy.
        source: ThreatId,
        /// Word put after the name of the copy, in the user's language.
        suffix: String,
    },
    /// Duplicates a security control.
    DuplicateControl {
        /// New ID.
        id: ControlId,
        /// The control to copy.
        source: ControlId,
        /// Word put after the name of the copy, in the user's language.
        suffix: String,
    },
    /// Duplicates a cybersecurity goal (controls are not copied).
    DuplicateGoal {
        /// New ID.
        id: GoalId,
        /// The goal to copy.
        source: GoalId,
        /// Word put after the name of the copy, in the user's language.
        suffix: String,
    },
    /// Duplicates a cybersecurity claim.
    DuplicateClaim {
        /// New ID.
        id: ClaimId,
        /// The claim to copy.
        source: ClaimId,
        /// Word put after the name of the copy, in the user's language.
        suffix: String,
    },
}

/// Why an edit could not be turned into ops. The text is for the user.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum EditError {
    /// The first line of an outline would turn the root from a gate into a
    /// step or the other way round.
    #[error("the first line must stay a gate (OR, AND, SEQ), or a step if the tree is one step")]
    RootKind,
    /// The feasibility level position does not exist.
    #[error("unknown feasibility level")]
    UnknownLevel,
    /// The factor position does not exist.
    #[error("unknown factor")]
    UnknownFactor,
    /// The factor level position does not exist.
    #[error("unknown factor level")]
    UnknownFactorLevel,
    /// A vocabulary position (property, category, scheme) does not exist.
    #[error("unknown choice")]
    UnknownChoice,
    /// The entity is gone (another editor removed it, or an undo).
    #[error("it no longer exists")]
    Missing,
    /// An empty name.
    #[error("the name is empty")]
    EmptyName,
    /// An asset needs at least one security property.
    #[error("an asset needs at least one security property")]
    NoProperties,
    /// The asset is still targeted by threats.
    #[error(
        "{0} threat scenario(s) still target this asset; remove them or change their asset first"
    )]
    AssetInUse(usize),
    /// The outline is not a tree.
    #[error("{0}")]
    Outline(#[from] OutlineError),
    /// The catalog reference does not parse.
    #[error("the reference does not match the catalog's format")]
    BadCatalogRef,
    /// A library item cannot go there.
    #[error("{0}")]
    Library(Phrase),
    /// The pack preset is not meant for this kind of element.
    #[error("{0}")]
    PresetDoesNotFit(Phrase),
    /// Copying or materializing a fragment subtree exceeded a model bound.
    #[error("copied subtree exceeds {resource} limit ({max})")]
    FragmentCopyLimit {
        /// The bounded resource that overflowed.
        resource: &'static str,
        /// The model bound on that resource.
        max: usize,
    },
    /// The selected node already uses a shared step or fragment.
    #[error("the selected node is already shared; use Unshare first")]
    AlreadyShared,
}

/// The refusal for a preset that does not fit `target`.
fn preset_fit_error(
    project: &Project,
    kind: aegis_model::ControlKind,
    target: ItemRef,
) -> EditError {
    let m = project.methodology();
    let ja = Language::Ja.code();
    let label = Phrase::Label {
        en: m.control_kind_label(kind).unwrap_or_default().to_owned(),
        ja: m
            .control_kind_label_for_lang(kind, ja)
            .unwrap_or_default()
            .to_owned(),
    };
    let interfaces = |kinds: &[aegis_model::InterfaceKind]| {
        let list = |lang: &str| {
            kinds
                .iter()
                .filter_map(|k| m.interface_kind_label_for_lang(*k, lang))
                .collect::<Vec<_>>()
                .join(", ")
        };
        Phrase::Label {
            en: list(Language::En.code()),
            ja: list(ja),
        }
    };
    let kinds = m.control_kind_interface_kinds(kind);
    let iface = match target {
        ItemRef::Component(id) => {
            if project.component_idx(&id).is_none() {
                return EditError::Missing;
            }
            None
        }
        ItemRef::Interface(id) => match project
            .interface_idx(&id)
            .and_then(|i| project.interface(i))
        {
            Some(i) => Some(i.kind()),
            None => return EditError::Missing,
        },
    };
    let phrase = match iface {
        Some(_) if kinds.is_empty() => Phrase::new("preset-for-components"),
        Some(k) => Phrase::new("preset-for-other-interfaces")
            .with_phrase("kinds", interfaces(kinds))
            .with_phrase("kind", interfaces(&[k])),
        None => Phrase::new("preset-for-interfaces").with_phrase("kinds", interfaces(kinds)),
    };
    EditError::PresetDoesNotFit(phrase.with_phrase("preset", label))
}

/// The shared step linked to a tree node, if any.
fn linked_shared_step(project: &Project, tree: TreeId, node: NodeId) -> Option<SharedStepId> {
    project.attack_tree_idx(&tree).and_then(|t| {
        let n = project.attack_tree(t)?.idx_of(&node)?;
        project.step_shared_id(t, n)
    })
}

/// The rating target of a tree step: its linked shared step, or the node itself.
pub(crate) fn step_op_target(project: &Project, tree: TreeId, node: NodeId) -> StepTarget {
    linked_shared_step(project, tree, node).map_or(StepTarget::Step(tree, node), StepTarget::Shared)
}

/// Copies rated fields between a step and a shared step, optionally clearing
/// the source. All values are read from the same pre-batch project.
pub(crate) fn transfer_step_fields_ops(
    project: &Project,
    from: StepTarget,
    to: StepTarget,
    clear_from: bool,
    p: &Provenance,
) -> Vec<Op> {
    let m = project.methodology();
    let (feasibility, factors, via, attack_type, attacker_type) = match from {
        StepTarget::Step(tree, node) => {
            let Some(t) = project.attack_tree_idx(&tree) else {
                return Vec::new();
            };
            let Some(n) = project.attack_tree(t).and_then(|tree| tree.idx_of(&node)) else {
                return Vec::new();
            };
            (
                project.step_feasibility(t, n),
                project.step_factors(t, n).collect::<Vec<_>>(),
                project.step_via(t, n),
                project.step_attack_type(t, n),
                project.step_attacker_type(t, n),
            )
        }
        StepTarget::Shared(id) => {
            let Some(idx) = project.shared_step_idx(&id) else {
                return Vec::new();
            };
            let Some(shared) = project.shared_step(idx) else {
                return Vec::new();
            };
            (
                shared.feasibility(),
                m.feasibility_factors()
                    .filter_map(|factor| shared.factor(factor).map(|level| (factor, level)))
                    .collect(),
                project.shared_step_via(idx),
                shared.attack_type(),
                shared.attacker_type(),
            )
        }
    };
    let mut ops = Vec::new();
    let mut copy = |target, value: &dyn Fn(StepTarget, bool) -> Op| {
        if from != to {
            ops.push(value(target, true));
        }
        if clear_from {
            ops.push(value(from, false));
        }
    };
    if let Some(level) = feasibility {
        copy(to, &|target: StepTarget, present: bool| {
            Op::SetStepFeasibility {
                target,
                level: present.then_some(level),
                provenance: p.clone(),
            }
        });
    }
    for (factor, level) in factors {
        copy(to, &|target: StepTarget, present: bool| Op::SetStepFactor {
            target,
            factor,
            level: present.then_some(level),
            provenance: p.clone(),
        });
    }
    if let Some(via) = via {
        copy(to, &|target: StepTarget, present: bool| Op::SetStepVia {
            target,
            via: present.then_some(via),
            provenance: p.clone(),
        });
    }
    if let Some(attack_type) = attack_type {
        copy(to, &|target: StepTarget, present: bool| {
            Op::SetStepAttackType {
                target,
                attack_type: present.then_some(attack_type),
                provenance: p.clone(),
            }
        });
    }
    if let Some(attacker_type) = attacker_type {
        copy(to, &|target: StepTarget, present: bool| {
            Op::SetStepAttackerType {
                target,
                attacker_type: present.then_some(attacker_type),
                provenance: p.clone(),
            }
        });
    }
    ops
}

/// Unlinks one shared step, first copying all of its rated fields onto the node.
fn unshare_step_ops(project: &Project, tree: TreeId, node: NodeId, p: &Provenance) -> Vec<Op> {
    let StepTarget::Shared(shared) = step_op_target(project, tree, node) else {
        return Vec::new();
    };
    let mut ops = vec![Op::UnuseSharedStep {
        tree,
        node,
        provenance: p.clone(),
    }];
    ops.extend(transfer_step_fields_ops(
        project,
        StepTarget::Shared(shared),
        StepTarget::Step(tree, node),
        false,
        p,
    ));
    ops
}

fn make_shared_fragment_ops(
    project: &Project,
    tree: TreeId,
    node: NodeId,
    id: TreeId,
    p: &Provenance,
) -> Result<Vec<Op>, EditError> {
    let t_idx = project.attack_tree_idx(&tree).ok_or(EditError::Missing)?;
    let src_tree = project.attack_tree(t_idx).ok_or(EditError::Missing)?;
    let n_idx = src_tree.idx_of(&node).ok_or(EditError::Missing)?;
    let src_node = src_tree.get(n_idx).ok_or(EditError::Missing)?;
    if project.step_shared(t_idx, n_idx).is_some() || project.step_fragment(t_idx, n_idx).is_some()
    {
        return Err(EditError::AlreadyShared);
    }
    let plan = crate::fragments::copy_subtree(
        project,
        tree,
        node,
        crate::fragments::CopyMode::PreserveReferences,
    )?;
    let mut ops = plan.new_tree_ops(id, TreeRole::Fragment, p)?;
    ops.extend(crate::tree_diff::collapse_subtree_ops(
        project, tree, node, p,
    )?);
    ops.extend(crate::tree_diff::clear_step_ops(project, tree, node, p));
    ops.extend(unneed_step_conditions_ops(project, tree, Some(node), p));
    if src_node.gate_kind().is_some() {
        ops.push(Op::SetTreeNodeKind {
            tree,
            id: node,
            gate: None,
            provenance: p.clone(),
        });
    }
    ops.push(Op::UseFragment {
        tree,
        node,
        fragment: id,
        provenance: p.clone(),
    });
    Ok(ops)
}

fn unshare_fragment_ops(
    project: &Project,
    tree: TreeId,
    node: NodeId,
    p: &Provenance,
) -> Result<Vec<Op>, EditError> {
    let t_idx = project.attack_tree_idx(&tree).ok_or(EditError::Missing)?;
    let host_tree = project.attack_tree(t_idx).ok_or(EditError::Missing)?;
    let n_idx = host_tree.idx_of(&node).ok_or(EditError::Missing)?;
    if project.step_fragment(t_idx, n_idx).is_none() {
        return Err(EditError::Missing);
    }
    let plan = crate::fragments::copy_subtree(
        project,
        tree,
        node,
        crate::fragments::CopyMode::Materialize,
    )?;
    let insert = plan.insert_ops(tree, node, host_tree.len(), p)?;
    let root_kind = plan.root_kind();
    let target_sr = StepRef { tree, node };
    let distributed = plan.materialized_assumptions(node);
    let mut pre_excludes = Vec::new();
    let mut post_excludes = Vec::new();
    for (_, aid, a) in project.assumptions() {
        let had_target = a.excludes_steps().contains(&target_sr);
        let add_nodes = distributed.get(&aid);
        if !had_target && add_nodes.is_none() {
            continue;
        }
        let trees: BTreeSet<TreeId> = a
            .excludes_trees()
            .iter()
            .filter_map(|&ti| project.attack_tree_id(ti))
            .collect();
        let existing: BTreeSet<StepRef> = a.excludes_steps().iter().copied().collect();
        let mut after = existing.clone();
        let mut without_target = None;
        if had_target && root_kind.is_some() {
            after.remove(&target_sr);
            without_target = Some(after.clone());
        }
        if let Some(nodes) = add_nodes {
            after.extend(nodes.iter().map(|&n| StepRef { tree, node: n }));
        }
        if trees.len().saturating_add(after.len()) > aegis_model::MAX_ASSUMPTION_EXCLUDES {
            return Err(EditError::FragmentCopyLimit {
                resource: "assumption_excludes",
                max: aegis_model::MAX_ASSUMPTION_EXCLUDES,
            });
        }
        let current = without_target.as_ref().unwrap_or(&existing);
        let changed_after = after != *current;
        if let Some(without) = without_target {
            pre_excludes.push((aid, trees.clone(), without));
        }
        if changed_after {
            post_excludes.push((aid, trees, after));
        }
    }

    let mut ops = crate::tree_diff::clear_step_ops(project, tree, node, p);
    ops.extend(unneed_step_conditions_ops(project, tree, Some(node), p));
    for (aid, trees, steps) in &pre_excludes {
        ops.push(set_excludes_op(*aid, trees, steps, p));
    }
    if root_kind.is_some() {
        ops.push(Op::SetTreeNodeKind {
            tree,
            id: node,
            gate: root_kind,
            provenance: p.clone(),
        });
    }
    ops.extend(insert);
    for (aid, trees, steps) in &post_excludes {
        ops.push(set_excludes_op(*aid, trees, steps, p));
    }
    Ok(ops)
}

/// Ops that clear the "through" of every step that goes through `item`
/// itself (a component's interfaces are not included).
pub(crate) fn clear_via_ops(project: &Project, item: ItemRef, p: &Provenance) -> Vec<Op> {
    let mut ops: Vec<_> = project
        .shared_steps()
        .filter(|(idx, _, _)| project.shared_step_via(*idx) == Some(item))
        .map(|(_, id, _)| Op::SetStepVia {
            target: StepTarget::Shared(id),
            via: None,
            provenance: p.clone(),
        })
        .collect();
    for (t_idx, n_idx) in project.steps_via(item) {
        if project.step_shared(t_idx, n_idx).is_some() {
            continue;
        }
        if let (Some(tree), Some(node)) = (
            project.attack_tree_id(t_idx),
            project.attack_tree(t_idx).and_then(|t| t.id_of(n_idx)),
        ) {
            ops.push(Op::SetStepVia {
                target: StepTarget::Step(tree, node),
                via: None,
                provenance: p.clone(),
            });
        }
    }
    ops
}

/// Ops that clear the rationale on `threat`'s link to `damage` (or on all its
/// links, for `None`), so a following unlink or removal undoes exactly.
fn clear_link_rationale(
    project: &Project,
    threat: ThreatId,
    damage: Option<DamageId>,
    p: &Provenance,
) -> Vec<Op> {
    let Some(t) = project
        .threat_scenario_idx(&threat)
        .and_then(|i| project.threat_scenario(i))
    else {
        return Vec::new();
    };
    t.damage_links()
        .into_iter()
        .filter(|l| !l.rationale.is_empty())
        .filter_map(|l| project.damage_scenario_id(l.damage))
        .filter(|d| damage.is_none_or(|want| want == *d))
        .map(|d| Op::SetDamageLinkRationale {
            threat,
            damage: d,
            text: "".into(),
            provenance: p.clone(),
        })
        .collect()
}

/// Ops that unapply every security control applied directly to `target`.
fn unapply_target_ops(project: &Project, target: ItemRef, p: &Provenance) -> Vec<Op> {
    project
        .controls_applied_to(target)
        .map(|(_, control, _)| Op::UnapplyControl {
            control,
            target,
            provenance: p.clone(),
        })
        .collect()
}

/// An element with a description cannot be removed, so every removal in an
/// edit is preceded by an op that clears its description. The edit is one
/// undo step, and undo brings back the element and then its text.
/// Every element that may need a condition, with the conditions it needs.
fn condition_needers(
    project: &Project,
) -> Vec<(aegis_model::ElementRef, &[aegis_model::ConditionIdx])> {
    use aegis_model::ElementRef as E;
    let elements = project
        .assets()
        .map(|(_, id, _)| E::Asset(id))
        .chain(project.components().map(|(_, id, _)| E::Component(id)))
        .chain(project.interfaces().map(|(_, id, _)| E::Interface(id)))
        .chain(project.threat_scenarios().map(|(_, id, _)| E::Threat(id)))
        .chain(project.attack_trees().map(|(_, id, _)| E::Tree(id)))
        .chain(project.cybersecurity_goals().map(|(_, id, _)| E::Goal(id)))
        .chain(
            project
                .cybersecurity_claims()
                .map(|(_, id, _)| E::Claim(id)),
        )
        .chain(project.assumptions().map(|(_, id, _)| E::Assumption(id)));
    elements
        .map(|e| (e, project.condition_link_ids(e)))
        .filter(|(_, l)| !l.is_empty())
        .collect()
}

/// `UnneedCondition` ops for every condition `element` needs.
fn unneed_conditions_ops(
    project: &Project,
    element: aegis_model::ElementRef,
    provenance: &Provenance,
) -> Vec<Op> {
    project
        .condition_link_ids(element)
        .iter()
        .filter_map(|&i| project.condition_id(i))
        .map(|condition| Op::UnneedCondition {
            element,
            condition,
            provenance: provenance.clone(),
        })
        .collect()
}

/// `UnneedStepCondition` ops for one step of `tree`, or for every step when
/// `node` is `None`.
fn unneed_step_conditions_ops(
    project: &Project,
    tree: TreeId,
    node: Option<NodeId>,
    provenance: &Provenance,
) -> Vec<Op> {
    let nodes: Vec<NodeId> = match node {
        Some(n) => vec![n],
        None => project
            .attack_tree_idx(&tree)
            .and_then(|i| project.attack_tree(i))
            .map(|t| t.iter().map(|(_, id, _)| id).collect())
            .unwrap_or_default(),
    };
    nodes
        .into_iter()
        .flat_map(|node| {
            project
                .step_condition_link_ids(tree, node)
                .iter()
                .filter_map(|&i| project.condition_id(i))
                .map(move |condition| (node, condition))
                .collect::<Vec<_>>()
        })
        .map(|(node, condition)| Op::UnneedStepCondition {
            tree,
            node,
            condition,
            provenance: provenance.clone(),
        })
        .collect()
}

fn clear_descriptions_before_removal(
    project: &Project,
    ops: Vec<Op>,
    provenance: &Provenance,
) -> Vec<Op> {
    use aegis_model::ElementRef as E;
    let mut out = Vec::with_capacity(ops.len());
    let mut removed_nodes = std::collections::HashSet::new();
    let mut excl: BTreeMap<AssumptionId, (BTreeSet<TreeId>, BTreeSet<StepRef>)> = project
        .assumptions()
        .map(|(_, id, a)| (id, assumption_excludes(project, a)))
        .collect();
    for op in ops {
        let target = match &op {
            Op::RemoveComponent { id } => Some(E::Component(*id)),
            Op::RemoveInterface { id } => Some(E::Interface(*id)),
            Op::RemoveDataFlow { id } => Some(E::DataFlow(*id)),
            Op::RemoveTrustBoundary { id } => Some(E::TrustBoundary(*id)),
            Op::RemoveAsset { id } => Some(E::Asset(*id)),
            Op::RemoveDamageScenario { id } => Some(E::Damage(*id)),
            Op::RemoveThreatScenario { id } => Some(E::Threat(*id)),
            Op::RemoveAttackTree { id } => Some(E::Tree(*id)),
            Op::RemoveSecurityControl { id } => Some(E::Control(*id)),
            Op::RemoveCybersecurityGoal { id } => Some(E::Goal(*id)),
            Op::RemoveCybersecurityClaim { id } => Some(E::Claim(*id)),
            Op::RemoveAssumption { id } => Some(E::Assumption(*id)),
            Op::RemoveSharedStep { id } => Some(E::SharedStep(*id)),
            Op::RemoveCondition { id } => Some(E::Condition(*id)),
            Op::RemoveParty { id } => Some(E::Party(*id)),
            Op::RemoveElement { id } => Some(E::Element(*id)),
            _ => None,
        };
        // Condition links block removal (the inverse cannot restore them), so
        // unneed them first in the same undo step (job 133).
        if let Some(target) = target {
            out.extend(unneed_conditions_ops(project, target, provenance));
        }
        match &op {
            Op::RemoveTreeNode { tree, id, .. } => {
                removed_nodes.insert((*tree, *id));
                let s = StepRef {
                    tree: *tree,
                    node: *id,
                };
                for (&aid, (trees, steps)) in &mut excl {
                    if steps.remove(&s) {
                        out.push(set_excludes_op(aid, trees, steps, provenance));
                    }
                }
                out.extend(unneed_step_conditions_ops(
                    project,
                    *tree,
                    Some(*id),
                    provenance,
                ));
            }
            Op::RemoveAttackTree { id } => {
                for (&aid, (trees, steps)) in &mut excl {
                    let prev_steps = steps.len();
                    steps.retain(|s| s.tree != *id);
                    if trees.remove(id) || steps.len() != prev_steps {
                        out.push(set_excludes_op(aid, trees, steps, provenance));
                    }
                }
                // Nodes taken out one by one earlier in this edit are done.
                out.extend(
                    unneed_step_conditions_ops(project, *id, None, provenance)
                        .into_iter()
                        .filter(|o| {
                            !matches!(o, Op::UnneedStepCondition { tree, node, .. }
                                if removed_nodes.contains(&(*tree, *node)))
                        }),
                );
            }
            Op::AddAssumption { id, .. } => {
                excl.entry(*id).or_default();
            }
            Op::SetAssumptionExcludes {
                id, trees, steps, ..
            } => {
                excl.insert(
                    *id,
                    (
                        trees.iter().copied().collect(),
                        steps.iter().copied().collect(),
                    ),
                );
            }
            Op::RemoveAssumption { id } => {
                excl.remove(id);
            }
            _ => {}
        }
        out.extend(unlink_requirement_links_ops(project, &op, provenance));
        if let Some(target) = target {
            out.extend(remove_trace_links_ops(project, target, provenance));
        }
        if let Some(target) = target.filter(|t| !project.external_refs(*t).is_empty()) {
            out.push(Op::SetExternalRefs {
                target,
                refs: [].into(),
                provenance: provenance.clone(),
            });
        }
        // List rows and misuse cases keep their existing description guard.
        if let Some(target) = target.filter(|&t| {
            project.description(t).is_some()
                && !matches!(t, E::Element(id) if project.element(id).is_some_and(|e| {
                    matches!(e.kind(), ElementKind::Term | ElementKind::Document | ElementKind::MisuseCase)
                }))
        }) {
            for (lang, _) in project.description_translations(target) {
                out.push(Op::SetDescriptionTranslation {
                    target,
                    lang: lang.into(),
                    text: "".into(),
                    provenance: provenance.clone(),
                });
            }
            out.push(Op::SetDescription {
                target,
                text: "".into(),
                provenance: provenance.clone(),
            });
        }
        out.push(op);
    }
    out
}

/// `UnlinkElement` ops for every element (requirements, verifications and
/// systems) that links what `op` removes (TRC-03, 210a): the model keeps a
/// linked damage scenario, goal, control, claim or requirement. Threats and
/// components are unlinked by their own edits.
fn unlink_requirement_links_ops(project: &Project, op: &Op, provenance: &Provenance) -> Vec<Op> {
    use aegis_model::LinkTarget;
    let target = match op {
        Op::RemoveCybersecurityGoal { id } => LinkTarget::Goal(*id),
        Op::RemoveSecurityControl { id } => LinkTarget::Control(*id),
        Op::RemoveElement { id } => LinkTarget::Requirement(*id),
        Op::RemoveDamageScenario { id } => LinkTarget::Damage(*id),
        Op::RemoveCybersecurityClaim { id } => LinkTarget::Claim(*id),
        _ => return Vec::new(),
    };
    ElementKind::ALL
        .iter()
        .flat_map(|&kind| project.elements(kind))
        .filter(|(_, e)| e.links().contains(&target))
        .map(|(id, _)| Op::UnlinkElement {
            id,
            target,
            provenance: provenance.clone(),
        })
        .collect()
}

/// `SetTraceLink` ops that remove every link that starts or ends at `target`.
fn remove_trace_links_ops(
    project: &Project,
    target: aegis_model::ElementRef,
    provenance: &Provenance,
) -> Vec<Op> {
    project
        .trace_links_from(target)
        .map(|(to, _)| (target, to))
        .chain(project.trace_sources(target).map(|from| (from, target)))
        .map(|(from, to)| Op::SetTraceLink {
            from,
            to,
            link: None,
            provenance: provenance.clone(),
        })
        .collect()
}

/// External references as typed, without the spaces around each text.
fn trimmed_refs(refs: &[aegis_model::ExternalRef]) -> Vec<aegis_model::ExternalRef> {
    refs.iter()
        .map(|r| aegis_model::ExternalRef {
            system: r.system,
            key: r.key.trim().into(),
            title: r.title.trim().into(),
            url: r.url.trim().into(),
            synced_ms: r.synced_ms,
        })
        .collect()
}

fn name(text: &str) -> Result<std::sync::Arc<str>, EditError> {
    let t = text.trim();
    if t.is_empty() {
        Err(EditError::EmptyName)
    } else {
        Ok(t.into())
    }
}

fn assumption_excludes(
    project: &Project,
    a: &aegis_model::Assumption,
) -> (BTreeSet<TreeId>, BTreeSet<StepRef>) {
    let trees = a
        .excludes_trees()
        .iter()
        .filter_map(|&t| project.attack_tree_id(t))
        .collect();
    (trees, a.excludes_steps().iter().copied().collect())
}

fn set_excludes_op(
    id: AssumptionId,
    trees: &BTreeSet<TreeId>,
    steps: &BTreeSet<StepRef>,
    p: &Provenance,
) -> Op {
    Op::SetAssumptionExcludes {
        id,
        trees: trees.iter().copied().collect(),
        steps: steps.iter().copied().collect(),
        provenance: p.clone(),
    }
}

fn step_ref(project: &Project, tree: TreeId, node: NodeId) -> Result<StepRef, EditError> {
    let idx = project.attack_tree_idx(&tree).ok_or(EditError::Missing)?;
    let t = project.attack_tree(idx).ok_or(EditError::Missing)?;
    let n_idx = t.idx_of(&node).ok_or(EditError::Missing)?;
    if t.get(n_idx).is_some_and(|n| n.gate_kind().is_some()) {
        return Err(EditError::UnknownChoice);
    }
    Ok(StepRef { tree, node })
}

fn set_member<T: Ord>(set: &mut BTreeSet<T>, value: T, present: bool) {
    if present {
        set.insert(value);
    } else {
        set.remove(&value);
    }
}

fn set_assumption_exclude_ops(
    project: &Project,
    assumption: AssumptionId,
    target: Selection,
    excluded: bool,
    p: Provenance,
) -> Result<Vec<Op>, EditError> {
    let idx = project
        .assumption_idx(&assumption)
        .ok_or(EditError::Missing)?;
    let a = project.assumption(idx).ok_or(EditError::Missing)?;
    let (mut trees, mut steps) = assumption_excludes(project, a);
    match target {
        Selection::Tree(tid) => {
            project.attack_tree_idx(&tid).ok_or(EditError::Missing)?;
            set_member(&mut trees, tid, excluded);
        }
        Selection::TreeNode(tree, node) => {
            set_member(&mut steps, step_ref(project, tree, node)?, excluded);
        }
        _ => return Err(EditError::UnknownChoice),
    }
    Ok(vec![set_excludes_op(assumption, &trees, &steps, &p)])
}

/// The name a duplicated element gets (UI-09.2).
fn copy_name(text: &str, suffix: &str) -> String {
    format!("{} {}", text.trim(), suffix.trim())
}

fn feasibility(
    project: &Project,
    level: Option<usize>,
) -> Result<Option<aegis_model::FeasibilityLevel>, EditError> {
    level
        .map(|i| {
            project
                .methodology()
                .feasibility_levels()
                .nth(i)
                .map(|(l, _, _)| l)
                .ok_or(EditError::UnknownLevel)
        })
        .transpose()
}

/// The node without its children, for a tree reduced to its root.
fn root_node_without_children(node: &aegis_model::Node) -> aegis_model::Node {
    match node.gate_kind() {
        Some(kind) => aegis_model::Node::gate(kind, node.label()),
        None => aegis_model::Node::step(node.label()),
    }
}

/// Appends the ops that make each step's through item and attack type what
/// the outline says. A step new to the tree starts with none.
fn note_ops(
    project: &Project,
    tree: TreeId,
    old: &AttackTree,
    notes: &[ResolvedNote],
    p: &Provenance,
    ops: &mut Vec<Op>,
) {
    let t_idx = project.attack_tree_idx(&tree);
    for (node, via, attack_type, uses) in notes {
        let was = old
            .idx_of(node)
            .filter(|&i| old.get(i).is_some_and(|n| n.gate_kind().is_none()))
            .zip(t_idx);
        let (cur_via, cur_type, cur_uses) = was.map_or((None, None, None), |(i, t)| {
            let used = match project.step_shared_id(t, i) {
                Some(step) => Some(Block::Step(step)),
                None => project.step_fragment_id(t, i).map(Block::Fragment),
            };
            (project.step_via(t, i), project.step_attack_type(t, i), used)
        });
        // A line without a mark leaves the link as it is.
        let uses = uses.unwrap_or(cur_uses);
        // A new link replaces the step's values with the block's, so only
        // values written on the line are set. A step that has values of its
        // own cannot be linked: the model refuses rather than drop them.
        let linked = uses != cur_uses && uses.is_some();
        if uses != cur_uses {
            match cur_uses {
                // Unlinking without a new block keeps the values on the step.
                Some(Block::Step(_)) if uses.is_none() => {
                    ops.extend(unshare_step_ops(project, tree, *node, p));
                }
                Some(Block::Step(_)) => ops.push(Op::UnuseSharedStep {
                    tree,
                    node: *node,
                    provenance: p.clone(),
                }),
                Some(Block::Fragment(_)) => ops.push(Op::UnuseFragment {
                    tree,
                    node: *node,
                    provenance: p.clone(),
                }),
                None => {}
            }
            match uses {
                Some(Block::Step(step)) => ops.push(Op::UseSharedStep {
                    tree,
                    node: *node,
                    step,
                    provenance: p.clone(),
                }),
                Some(Block::Fragment(fragment)) => ops.push(Op::UseFragment {
                    tree,
                    node: *node,
                    fragment,
                    provenance: p.clone(),
                }),
                None => {}
            }
        }
        let target = match uses {
            Some(Block::Step(step)) => StepTarget::Shared(step),
            _ => StepTarget::Step(tree, *node),
        };
        if cur_via != *via && !(linked && via.is_none()) {
            ops.push(Op::SetStepVia {
                target,
                via: *via,
                provenance: p.clone(),
            });
        }
        if cur_type != *attack_type && !(linked && attack_type.is_none()) {
            ops.push(Op::SetStepAttackType {
                target,
                attack_type: *attack_type,
                provenance: p.clone(),
            });
        }
    }
}

fn threats_on_tree(project: &Project, tree: TreeId) -> Vec<ThreatId> {
    let Some(t_idx) = project.attack_tree_idx(&tree) else {
        return Vec::new();
    };
    project
        .threat_scenarios()
        .filter(|(_, _, t)| t.attack_tree() == Some(t_idx))
        .map(|(_, id, _)| id)
        .collect()
}

/// The system of a component, if it exists and has one.
fn component_system(project: &Project, id: &ComponentId) -> Option<ElementId> {
    project.component(project.component_idx(id)?)?.system()
}

/// The element `id`, if it is a system.
pub(crate) fn live_system(
    project: &Project,
    id: ElementId,
) -> Result<&aegis_model::Element, EditError> {
    project
        .element(id)
        .filter(|e| e.kind() == ElementKind::System)
        .ok_or(EditError::Missing)
}

/// The element `id`, if it is a function.
fn live_function(project: &Project, id: ElementId) -> Result<&aegis_model::Element, EditError> {
    project
        .element(id)
        .filter(|e| e.kind() == ElementKind::Function)
        .ok_or(EditError::Missing)
}

/// The edit of the party or condition that a project-list edit stands for,
/// or `None` for the lists kept as plain elements.
fn typed_list_edit(edit: &Edit) -> Result<Option<Edit>, EditError> {
    use aegis_model::{ConditionId, PartyId, PartyKind};
    use {ProjectListField as F, ProjectListKind as L};
    let party = |id: &ElementId| PartyId::from_uuid(*id.as_uuid()).map_err(|_| EditError::Missing);
    let condition =
        |id: &ElementId| ConditionId::from_uuid(*id.as_uuid()).map_err(|_| EditError::Missing);
    Ok(Some(match edit {
        Edit::AddProjectListRow { list, id, name } => match list {
            L::Parties => Edit::AddParty {
                id: party(id)?,
                name: name.clone(),
                kind: PartyKind::Other,
            },
            L::Conditions => Edit::AddCondition {
                id: condition(id)?,
                name: name.clone(),
            },
            L::Glossary | L::Documents => return Ok(None),
        },
        Edit::RemoveProjectListRow { list, id } => match list {
            L::Parties => Edit::RemoveParty { party: party(id)? },
            L::Conditions => Edit::RemoveCondition {
                condition: condition(id)?,
            },
            L::Glossary | L::Documents => return Ok(None),
        },
        Edit::SetProjectListField {
            list,
            id,
            field,
            text,
        } => match (list, field) {
            (L::Glossary | L::Documents, _) => return Ok(None),
            (L::Parties, F::Name) => Edit::RenameParty {
                party: party(id)?,
                name: text.clone(),
            },
            (L::Parties, F::Role) => Edit::SetPartyKind {
                party: party(id)?,
                kind: PartyKind::from_str(text).ok_or(EditError::UnknownChoice)?,
            },
            (L::Conditions, F::Name) => Edit::RenameCondition {
                condition: condition(id)?,
                name: text.clone(),
            },
            (L::Conditions, F::Present) => Edit::SetConditionPresent {
                condition: condition(id)?,
                present: text.parse().map_err(|_| EditError::UnknownChoice)?,
            },
            _ => return Err(EditError::UnknownChoice),
        },
        _ => return Ok(None),
    }))
}

/// The element `id`, if it belongs to `list`.
fn live_project_list_row(
    project: &Project,
    list: ProjectListKind,
    id: ElementId,
) -> Result<&aegis_model::Element, EditError> {
    project
        .element(id)
        .filter(|e| Some(e.kind()) == list.element_kind())
        .ok_or(EditError::Missing)
}

/// The element `id`, if it is a live misuse case.
fn live_misuse_case(project: &Project, id: ElementId) -> Result<&aegis_model::Element, EditError> {
    project
        .element(id)
        .filter(|e| e.kind() == ElementKind::MisuseCase)
        .ok_or(EditError::Missing)
}

fn is_requirement_record(kind: ElementKind) -> bool {
    matches!(kind, ElementKind::Requirement | ElementKind::Verification)
}

fn requirement_record(
    project: &Project,
    kind: ElementKind,
    id: ElementId,
) -> Result<&aegis_model::Element, EditError> {
    project
        .element(id)
        .filter(|e| is_requirement_record(kind) && e.kind() == kind)
        .ok_or(EditError::Missing)
}

/// Attribute key for a project-list field, or `None` for the element's name.
fn project_list_attr_key(
    list: ProjectListKind,
    field: ProjectListField,
) -> Result<Option<&'static str>, EditError> {
    match (list, field) {
        (_, ProjectListField::Name) => Ok(None),
        (ProjectListKind::Glossary, ProjectListField::Description) => Ok(Some("description")),
        (ProjectListKind::Glossary, ProjectListField::Japanese) => Ok(Some("ja")),
        (ProjectListKind::Documents, ProjectListField::DocumentId) => Ok(Some("document-id")),
        (ProjectListKind::Documents, ProjectListField::Version) => Ok(Some("version")),
        (ProjectListKind::Documents, ProjectListField::Link) => Ok(Some("link")),
        _ => Err(EditError::UnknownChoice),
    }
}

/// The components a move to `system` changes, once each, in the given order.
fn move_targets(
    project: &Project,
    components: &[ComponentId],
    system: Option<ElementId>,
) -> Result<Vec<ComponentId>, EditError> {
    if let Some(s) = system {
        live_system(project, s)?;
    }
    let mut out: Vec<ComponentId> = Vec::new();
    for id in components {
        let c = project
            .component_idx(id)
            .and_then(|i| project.component(i))
            .ok_or(EditError::Missing)?;
        if c.parent().is_none() && c.system() != system && !out.contains(id) {
            out.push(*id);
        }
    }
    Ok(out)
}

impl Edit {
    /// Builds the ops for this edit against `project` and its methodology.
    /// The provenance records who made the change and when.
    ///
    /// # Errors
    ///
    /// [`EditError`] if a position does not exist, an entity is gone, or
    /// the input is invalid. The model checks everything else when the ops
    /// are applied.
    #[allow(clippy::too_many_lines)]
    pub fn to_ops(
        &self,
        project: &Project,
        actor: &str,
        now_ms: u64,
    ) -> Result<Vec<Op>, EditError> {
        if let Some(edit) = typed_list_edit(self)? {
            return edit.to_ops(project, actor, now_ms);
        }
        if self.unchanged(project) {
            return Ok(Vec::new());
        }
        let m = project.methodology();
        let p = Provenance::human(actor, now_ms);
        let clearing = p.clone();
        let ops = match self {
            Edit::Batch(items) => {
                let mut ops = Vec::new();
                let mut added_misuse = std::collections::HashSet::new();
                for item in items {
                    if let Edit::SetMisuseCaseDescription { id, text } = item
                        && added_misuse.contains(id)
                    {
                        let trimmed = text.trim();
                        if !trimmed.is_empty() {
                            ops.push(Op::SetElementAttribute {
                                id: *id,
                                key: "description".into(),
                                value: Some(AttrValue::Text(trimmed.into())),
                                provenance: p.clone(),
                            });
                        }
                        continue;
                    }
                    ops.extend(item.to_ops(project, actor, now_ms)?);
                    if let Edit::AddMisuseCase { id, .. } = item {
                        added_misuse.insert(*id);
                    }
                }
                ops
            }
            Edit::SetDescription { target, text } => {
                let normalized: std::sync::Arc<str> =
                    text.replace("\r\n", "\n").replace('\r', "\n").into();
                let mut ops = Vec::new();
                if normalized.is_empty() {
                    for (lang, _) in project.description_translations(*target) {
                        ops.push(Op::SetDescriptionTranslation {
                            target: *target,
                            lang: lang.into(),
                            text: "".into(),
                            provenance: p.clone(),
                        });
                    }
                }
                ops.push(Op::SetDescription {
                    target: *target,
                    text: normalized,
                    provenance: p,
                });
                ops
            }
            Edit::SetTraceLink { from, to, kind } => vec![Op::SetTraceLink {
                from: *from,
                to: *to,
                link: kind.as_ref().map(|kind| aegis_model::TraceLink {
                    kind: kind.trim().into(),
                    confirmed: project.source_stamp(*from),
                }),
                provenance: p,
            }],
            Edit::SetExternalRefs { target, refs } => vec![Op::SetExternalRefs {
                target: *target,
                refs: trimmed_refs(refs).into(),
                provenance: p,
            }],
            Edit::SetDescriptionTranslation { target, lang, text } => {
                vec![Op::SetDescriptionTranslation {
                    target: *target,
                    lang: lang.trim().to_owned().into(),
                    text: text.replace("\r\n", "\n").replace('\r', "\n").into(),
                    provenance: p,
                }]
            }
            Edit::SetProjectLanguages { langs } => vec![Op::SetProjectLanguages {
                langs: langs.iter().map(|l| l.trim().into()).collect(),
                provenance: p,
            }],
            Edit::SetStepFeasibility { tree, node, level } => vec![Op::SetStepFeasibility {
                target: step_op_target(project, *tree, *node),
                level: feasibility(project, *level)?,
                provenance: p,
            }],
            Edit::SetStepVia { tree, node, via } => vec![Op::SetStepVia {
                target: step_op_target(project, *tree, *node),
                via: *via,
                provenance: p,
            }],
            Edit::SetStepAttackType {
                tree,
                node,
                attack_type,
            } => vec![Op::SetStepAttackType {
                target: step_op_target(project, *tree, *node),
                attack_type: attack_type
                    .map(|i| m.attack_types().nth(i).ok_or(EditError::UnknownChoice))
                    .transpose()?,
                provenance: p,
            }],
            Edit::SetStepAttackerType {
                tree,
                node,
                attacker_type,
            } => vec![Op::SetStepAttackerType {
                target: step_op_target(project, *tree, *node),
                attacker_type: attacker_type
                    .map(|i| m.attacker_types().nth(i).ok_or(EditError::UnknownChoice))
                    .transpose()?,
                provenance: p,
            }],
            Edit::SetStepFactor {
                tree,
                node,
                factor,
                level,
            } => {
                let f = m
                    .feasibility_factors()
                    .nth(*factor)
                    .ok_or(EditError::UnknownFactor)?;
                let level = match level {
                    Some(i) => Some(
                        m.factor_levels(f)
                            .nth(*i)
                            .ok_or(EditError::UnknownFactorLevel)?,
                    ),
                    None => None,
                };
                vec![Op::SetStepFactor {
                    target: step_op_target(project, *tree, *node),
                    factor: f,
                    level,
                    provenance: p,
                }]
            }
            Edit::SetStepMitigation {
                tree,
                node,
                control,
                level,
            } => vec![Op::SetStepMitigation {
                tree: *tree,
                node: *node,
                control: *control,
                feasibility: feasibility(project, *level)?,
                provenance: p,
            }],

            Edit::AddSharedStep { id, name: n } => vec![Op::AddSharedStep {
                id: *id,
                name: name(n)?,
                provenance: p,
            }],
            Edit::RenameSharedStep {
                shared_step,
                name: n,
            } => vec![Op::RenameSharedStep {
                id: *shared_step,
                name: name(n)?,
                provenance: p,
            }],
            Edit::RemoveSharedStep { shared_step } => {
                let shared_idx = project
                    .shared_step_idx(shared_step)
                    .ok_or(EditError::Missing)?;
                let mut users = Vec::new();
                for (t_idx, tree_id, tree) in project.attack_trees() {
                    for (n_idx, node_id, _) in tree.iter() {
                        if project.step_shared(t_idx, n_idx) == Some(shared_idx) {
                            users.push((tree_id, node_id));
                        }
                    }
                }
                users.sort_by_key(|(tree, node)| (*tree, *node));
                let mut ops = Vec::new();
                for (tree, node) in users {
                    ops.extend(unshare_step_ops(project, tree, node, &p));
                }
                ops.extend(transfer_step_fields_ops(
                    project,
                    StepTarget::Shared(*shared_step),
                    StepTarget::Shared(*shared_step),
                    true,
                    &p,
                ));
                ops.push(Op::RemoveSharedStep { id: *shared_step });
                ops
            }
            Edit::UseSharedStep {
                tree,
                node,
                shared_step,
            } => vec![Op::UseSharedStep {
                tree: *tree,
                node: *node,
                step: *shared_step,
                provenance: p,
            }],
            Edit::UnuseSharedStep { tree, node } => {
                if !matches!(step_op_target(project, *tree, *node), StepTarget::Shared(_)) {
                    return Err(EditError::Missing);
                }
                unshare_step_ops(project, *tree, *node, &p)
            }
            Edit::SetSharedStepFeasibility { shared_step, level } => vec![Op::SetStepFeasibility {
                target: StepTarget::Shared(*shared_step),
                level: *level,
                provenance: p,
            }],
            Edit::SetSharedStepFactor {
                shared_step,
                factor,
                level,
            } => vec![Op::SetStepFactor {
                target: StepTarget::Shared(*shared_step),
                factor: *factor,
                level: *level,
                provenance: p,
            }],
            Edit::SetSharedStepVia { shared_step, via } => vec![Op::SetStepVia {
                target: StepTarget::Shared(*shared_step),
                via: *via,
                provenance: p,
            }],
            Edit::SetSharedStepAttackType {
                shared_step,
                attack_type,
            } => vec![Op::SetStepAttackType {
                target: StepTarget::Shared(*shared_step),
                attack_type: *attack_type,
                provenance: p,
            }],
            Edit::SetSharedStepAttackerType {
                shared_step,
                attacker_type,
            } => vec![Op::SetStepAttackerType {
                target: StepTarget::Shared(*shared_step),
                attacker_type: *attacker_type,
                provenance: p,
            }],
            Edit::MakeShared { tree, node, id } => {
                let t_idx = project.attack_tree_idx(tree).ok_or(EditError::Missing)?;
                let attack_tree = project.attack_tree(t_idx).ok_or(EditError::Missing)?;
                let n_idx = attack_tree.idx_of(node).ok_or(EditError::Missing)?;
                let step = attack_tree.get(n_idx).ok_or(EditError::Missing)?;
                if step.gate_kind().is_some() || project.step_shared(t_idx, n_idx).is_some() {
                    return Err(EditError::Missing);
                }
                let local = StepTarget::Step(*tree, *node);
                let shared = StepTarget::Shared(*id);
                let mut ops = vec![Op::AddSharedStep {
                    id: *id,
                    name: name(step.label())?,
                    provenance: p.clone(),
                }];
                ops.extend(transfer_step_fields_ops(project, local, shared, true, &p));
                ops.push(Op::UseSharedStep {
                    tree: *tree,
                    node: *node,
                    step: *id,
                    provenance: p,
                });
                ops
            }
            Edit::MakeSharedFragment { tree, node, id } => {
                make_shared_fragment_ops(project, *tree, *node, *id, &p)?
            }
            Edit::Unshare { tree, node } => {
                let t_idx = project.attack_tree_idx(tree).ok_or(EditError::Missing)?;
                let src_tree = project.attack_tree(t_idx).ok_or(EditError::Missing)?;
                let n_idx = src_tree.idx_of(node).ok_or(EditError::Missing)?;
                if project.step_fragment(t_idx, n_idx).is_some() {
                    unshare_fragment_ops(project, *tree, *node, &p)?
                } else if project.step_shared(t_idx, n_idx).is_some() {
                    unshare_step_ops(project, *tree, *node, &p)
                } else {
                    return Err(EditError::Missing);
                }
            }

            Edit::AddAsset {
                id,
                name: n,
                properties,
            } => {
                let mut set = PropertySet::default();
                for &i in properties {
                    set = set.with(m.properties().nth(i).ok_or(EditError::UnknownChoice)?);
                }
                if set.is_empty() {
                    return Err(EditError::NoProperties);
                }
                vec![Op::AddAsset {
                    id: *id,
                    name: name(n)?,
                    properties: set,
                    provenance: p,
                }]
            }
            Edit::AddAssetBound {
                id,
                name: n,
                properties,
                component,
            } => {
                let mut set = PropertySet::default();
                for &i in properties {
                    set = set.with(m.properties().nth(i).ok_or(EditError::UnknownChoice)?);
                }
                if set.is_empty() {
                    return Err(EditError::NoProperties);
                }
                vec![
                    Op::AddAsset {
                        id: *id,
                        name: name(n)?,
                        properties: set,
                        provenance: p.clone(),
                    },
                    Op::SetAssetComponent {
                        asset: *id,
                        component: Some(*component),
                        provenance: p,
                    },
                ]
            }
            Edit::RenameAsset { asset, name: n } => vec![Op::RenameAsset {
                id: *asset,
                name: name(n)?,
                provenance: p,
            }],
            Edit::SetAssetProperty {
                asset,
                property,
                on,
            } => {
                let a = project
                    .asset_idx(asset)
                    .and_then(|i| project.asset(i))
                    .ok_or(EditError::Missing)?;
                let prop = m
                    .properties()
                    .nth(*property)
                    .ok_or(EditError::UnknownChoice)?;
                let set = if *on {
                    a.properties().with(prop)
                } else {
                    a.properties()
                        .iter()
                        .filter(|q| *q != prop)
                        .fold(PropertySet::default(), PropertySet::with)
                };
                if set.is_empty() {
                    return Err(EditError::NoProperties);
                }
                vec![Op::SetAssetProperties {
                    id: *asset,
                    properties: set,
                    provenance: p,
                }]
            }
            Edit::SetAssetProperties { asset, properties } => {
                let mut set = PropertySet::default();
                for &i in properties {
                    set = set.with(m.properties().nth(i).ok_or(EditError::UnknownChoice)?);
                }
                if set.is_empty() {
                    return Err(EditError::NoProperties);
                }
                vec![Op::SetAssetProperties {
                    id: *asset,
                    properties: set,
                    provenance: p,
                }]
            }
            Edit::SetAssetComponent { asset, component } => vec![Op::SetAssetComponent {
                asset: *asset,
                component: *component,
                provenance: p,
            }],
            Edit::RemoveAsset { asset } => {
                let idx = project.asset_idx(asset).ok_or(EditError::Missing)?;
                let a = project.asset(idx).ok_or(EditError::Missing)?;
                let threats = project
                    .threat_scenarios()
                    .filter(|(_, _, t)| t.asset() == idx)
                    .count();
                if threats > 0 {
                    return Err(EditError::AssetInUse(threats));
                }
                let mut ops = Vec::new();
                if a.component().is_some() {
                    ops.push(Op::SetAssetComponent {
                        asset: *asset,
                        component: None,
                        provenance: p.clone(),
                    });
                }
                ops.push(Op::RemoveAsset { id: *asset });
                ops
            }

            Edit::AddComponent {
                id,
                name: n,
                parent,
            } => vec![Op::AddComponent {
                id: *id,
                name: name(n)?,
                parent: *parent,
                provenance: p,
            }],
            Edit::RenameComponent { component, name: n } => vec![Op::RenameComponent {
                id: *component,
                name: name(n)?,
                provenance: p,
            }],
            Edit::SetComponentParent { component, parent } => {
                let mut ops = Vec::new();
                if parent.is_some() && component_system(project, component).is_some() {
                    ops.push(Op::SetComponentSystem {
                        id: *component,
                        system: None,
                        provenance: p.clone(),
                    });
                }
                ops.push(Op::SetComponentParent {
                    id: *component,
                    parent: *parent,
                    provenance: p,
                });
                ops
            }
            Edit::AddSystem { id, name: n } => vec![Op::AddElement {
                id: *id,
                kind: ElementKind::System,
                name: name(n)?,
                provenance: p,
            }],
            Edit::RenameSystem { system, name: n } => {
                live_system(project, *system)?;
                vec![Op::RenameElement {
                    id: *system,
                    name: name(n)?,
                    provenance: p,
                }]
            }
            Edit::RemoveSystem { system } => {
                let el = live_system(project, *system)?;
                let mut ops = Vec::new();
                for (_, id, c) in project.components() {
                    if c.system() == Some(*system) {
                        ops.push(Op::SetComponentSystem {
                            id,
                            system: None,
                            provenance: p.clone(),
                        });
                    }
                }
                for (key, _) in el.attributes() {
                    ops.push(Op::SetElementAttribute {
                        id: *system,
                        key: key.clone(),
                        value: None,
                        provenance: p.clone(),
                    });
                }
                for &target in el.links() {
                    ops.push(Op::UnlinkElement {
                        id: *system,
                        target,
                        provenance: p.clone(),
                    });
                }
                ops.extend(crate::base::remove_links_ops(project, *system, &p));
                ops.push(Op::RemoveElement { id: *system });
                ops
            }
            Edit::AddSystemComponent {
                id,
                name: n,
                system,
            } => {
                let mut ops = vec![Op::AddComponent {
                    id: *id,
                    name: name(n)?,
                    parent: None,
                    provenance: p.clone(),
                }];
                if let Some(s) = system {
                    live_system(project, *s)?;
                    ops.push(Op::SetComponentSystem {
                        id: *id,
                        system: Some(*s),
                        provenance: p,
                    });
                }
                ops
            }
            Edit::AddTrustBoundaryAround {
                id,
                name: n,
                components,
            } => {
                let mut members: Vec<ComponentId> = Vec::new();
                for c in components {
                    if project.component_idx(c).is_none() {
                        return Err(EditError::Missing);
                    }
                    if !members.contains(c) {
                        members.push(*c);
                    }
                }
                vec![Op::AddTrustBoundary {
                    id: *id,
                    name: name(n)?,
                    components: members,
                    provenance: p,
                }]
            }
            Edit::AddFunction {
                id,
                name: n,
                component,
            } => {
                let mut ops = vec![Op::AddElement {
                    id: *id,
                    kind: ElementKind::Function,
                    name: name(n)?,
                    provenance: p.clone(),
                }];
                if let Some(c) = component {
                    if project.component_idx(c).is_none() {
                        return Err(EditError::Missing);
                    }
                    ops.push(Op::LinkElement {
                        id: *id,
                        target: aegis_model::LinkTarget::Component(*c),
                        provenance: p,
                    });
                }
                ops
            }
            Edit::RenameFunction { function, name: n } => {
                live_function(project, *function)?;
                vec![Op::RenameElement {
                    id: *function,
                    name: name(n)?,
                    provenance: p,
                }]
            }
            Edit::RemoveFunction { function } => {
                let el = live_function(project, *function)?;
                let mut ops = Vec::new();
                for (key, _) in el.attributes() {
                    ops.push(Op::SetElementAttribute {
                        id: *function,
                        key: key.clone(),
                        value: None,
                        provenance: p.clone(),
                    });
                }
                for &target in el.links() {
                    ops.push(Op::UnlinkElement {
                        id: *function,
                        target,
                        provenance: p.clone(),
                    });
                }
                ops.extend(crate::base::remove_links_ops(project, *function, &p));
                ops.push(Op::RemoveElement { id: *function });
                ops
            }
            Edit::AddProjectListRow { list, id, name: n } => vec![Op::AddElement {
                id: *id,
                kind: list.element_kind().ok_or(EditError::Missing)?,
                name: name(n)?,
                provenance: p,
            }],
            Edit::SetProjectListField {
                list,
                id,
                field,
                text,
            } => {
                live_project_list_row(project, *list, *id)?;
                match project_list_attr_key(*list, *field)? {
                    None => vec![Op::RenameElement {
                        id: *id,
                        name: name(text)?,
                        provenance: p,
                    }],
                    Some(key) => {
                        let trimmed = text.trim();
                        let value = (!trimmed.is_empty()).then(|| AttrValue::Text(trimmed.into()));
                        vec![Op::SetElementAttribute {
                            id: *id,
                            key: key.into(),
                            value,
                            provenance: p,
                        }]
                    }
                }
            }
            Edit::RemoveProjectListRow { list, id } => {
                let el = live_project_list_row(project, *list, *id)?;
                let mut ops = Vec::with_capacity(el.attributes().len() + 1);
                for (key, _) in el.attributes() {
                    ops.push(Op::SetElementAttribute {
                        id: *id,
                        key: key.clone(),
                        value: None,
                        provenance: p.clone(),
                    });
                }
                ops.push(Op::RemoveElement { id: *id });
                ops
            }
            Edit::MoveToSystem { components, system } => {
                move_targets(project, components, *system)?
                    .into_iter()
                    .map(|id| Op::SetComponentSystem {
                        id,
                        system: *system,
                        provenance: p.clone(),
                    })
                    .collect()
            }
            Edit::LinkToSystem { system, target } => {
                live_system(project, *system)?;
                vec![Op::LinkElement {
                    id: *system,
                    target: *target,
                    provenance: p,
                }]
            }
            Edit::UnlinkFromSystem { system, target } => {
                live_system(project, *system)?;
                vec![Op::UnlinkElement {
                    id: *system,
                    target: *target,
                    provenance: p,
                }]
            }
            Edit::SetSystemKind { system, external } => {
                live_system(project, *system)?;
                vec![Op::SetElementAttribute {
                    id: *system,
                    key: crate::systems::SYSTEM_KIND_KEY.into(),
                    value: external.then(|| aegis_model::AttrValue::Choice("external".into())),
                    provenance: p,
                }]
            }
            Edit::RemoveComponent { component } => {
                let c_idx = project.component_idx(component).ok_or(EditError::Missing)?;
                let mut ops = Vec::new();
                // Steps that go through the component or its interfaces lose
                // their "through" first (CFG-01), and applied settings are
                // unapplied (CFG-03).
                ops.extend(clear_via_ops(project, ItemRef::Component(*component), &p));
                ops.extend(unapply_target_ops(
                    project,
                    ItemRef::Component(*component),
                    &p,
                ));
                let target = aegis_model::LinkTarget::Component(*component);
                // Functions and requirements that link the component.
                for (id, e) in ElementKind::ALL.iter().flat_map(|&k| project.elements(k)) {
                    if e.links().contains(&target) {
                        ops.push(Op::UnlinkElement {
                            id,
                            target,
                            provenance: p.clone(),
                        });
                    }
                }
                for (_, iface_id, iface) in project.interfaces() {
                    if iface.component() == c_idx {
                        ops.extend(clear_via_ops(project, ItemRef::Interface(iface_id), &p));
                        ops.extend(unapply_target_ops(
                            project,
                            ItemRef::Interface(iface_id),
                            &p,
                        ));
                    }
                }
                for (_, child_id, child) in project.components() {
                    if child.parent() == Some(c_idx) {
                        ops.push(Op::SetComponentParent {
                            id: child_id,
                            parent: None,
                            provenance: p.clone(),
                        });
                    }
                }
                for (_, asset_id, asset) in project.assets() {
                    if asset.component() == Some(c_idx) {
                        ops.push(Op::SetAssetComponent {
                            asset: asset_id,
                            component: None,
                            provenance: p.clone(),
                        });
                    }
                }
                let iface_indices: Vec<_> = project
                    .interfaces()
                    .filter(|(_, _, i)| i.component() == c_idx)
                    .map(|(idx, id, _)| (idx, id))
                    .collect();
                for (_, df_id, df) in project.data_flows() {
                    if df.from() == c_idx || df.to() == c_idx {
                        ops.push(Op::RemoveDataFlow { id: df_id });
                    } else if df
                        .interface()
                        .is_some_and(|i_idx| iface_indices.iter().any(|(idx, _)| *idx == i_idx))
                    {
                        ops.push(Op::SetDataFlowInterface {
                            id: df_id,
                            interface: None,
                            provenance: p.clone(),
                        });
                    }
                }
                for (_, iface_id) in iface_indices {
                    ops.push(Op::RemoveInterface { id: iface_id });
                }
                for (_, tb_id, tb) in project.trust_boundaries() {
                    if tb.contains(c_idx) {
                        ops.push(Op::RemoveBoundaryComponent {
                            boundary: tb_id,
                            component: *component,
                            provenance: p.clone(),
                        });
                    }
                }
                if component_system(project, component).is_some() {
                    ops.push(Op::SetComponentSystem {
                        id: *component,
                        system: None,
                        provenance: p.clone(),
                    });
                }
                if project
                    .component(c_idx)
                    .is_some_and(|c| c.diagram_position().is_some())
                {
                    ops.push(Op::SetComponentPosition {
                        id: *component,
                        position: None,
                        provenance: p.clone(),
                    });
                }
                ops.push(Op::RemoveComponent { id: *component });
                ops
            }
            Edit::SetComponentPosition {
                component,
                position,
            } => {
                if project
                    .component_idx(component)
                    .and_then(|i| project.component(i))
                    .is_none()
                {
                    return Err(EditError::Missing);
                }
                vec![Op::SetComponentPosition {
                    id: *component,
                    position: *position,
                    provenance: p,
                }]
            }
            Edit::ResetComponentPositions { components } => {
                let mut ids = components.clone();
                ids.sort_unstable();
                ids.dedup();
                let mut ops = Vec::new();
                for id in ids {
                    let idx = project.component_idx(&id).ok_or(EditError::Missing)?;
                    let c = project.component(idx).ok_or(EditError::Missing)?;
                    if c.diagram_position().is_some() {
                        ops.push(Op::SetComponentPosition {
                            id,
                            position: None,
                            provenance: p.clone(),
                        });
                    }
                }
                ops
            }
            Edit::AddInterface {
                id,
                name: n,
                component,
                kind,
            } => vec![Op::AddInterface {
                id: *id,
                name: name(n)?,
                component: *component,
                kind: m
                    .interface_kinds()
                    .nth(*kind)
                    .ok_or(EditError::UnknownChoice)?,
                provenance: p,
            }],
            Edit::RenameInterface { interface, name: n } => vec![Op::RenameInterface {
                id: *interface,
                name: name(n)?,
                provenance: p,
            }],
            Edit::SetInterfaceKind { interface, kind } => vec![Op::SetInterfaceKind {
                id: *interface,
                kind: m
                    .interface_kinds()
                    .nth(*kind)
                    .ok_or(EditError::UnknownChoice)?,
                provenance: p,
            }],
            Edit::RemoveInterface { interface } => {
                let i_idx = project.interface_idx(interface).ok_or(EditError::Missing)?;
                let mut ops = clear_via_ops(project, ItemRef::Interface(*interface), &p);
                ops.extend(unapply_target_ops(
                    project,
                    ItemRef::Interface(*interface),
                    &p,
                ));
                ops.extend(
                    project
                        .data_flows()
                        .filter(|(_, _, df)| df.interface() == Some(i_idx))
                        .map(|(_, df_id, _)| Op::SetDataFlowInterface {
                            id: df_id,
                            interface: None,
                            provenance: p.clone(),
                        }),
                );
                ops.push(Op::RemoveInterface { id: *interface });
                ops
            }
            Edit::AddDataFlow {
                id,
                name: n,
                from,
                to,
                interface,
            } => vec![Op::AddDataFlow {
                id: *id,
                name: name(n)?,
                from: *from,
                to: *to,
                interface: *interface,
                provenance: p,
            }],
            Edit::RenameDataFlow { data_flow, name: n } => vec![Op::RenameDataFlow {
                id: *data_flow,
                name: name(n)?,
                provenance: p,
            }],
            Edit::SetDataFlowInterface {
                data_flow,
                interface,
            } => vec![Op::SetDataFlowInterface {
                id: *data_flow,
                interface: *interface,
                provenance: p,
            }],
            Edit::RemoveDataFlow { data_flow } => {
                if project.data_flow_idx(data_flow).is_none() {
                    return Err(EditError::Missing);
                }
                vec![Op::RemoveDataFlow { id: *data_flow }]
            }
            Edit::AddTrustBoundary { id, name: n } => vec![Op::AddTrustBoundary {
                id: *id,
                name: name(n)?,
                components: Vec::new(),
                provenance: p,
            }],
            Edit::RenameTrustBoundary { boundary, name: n } => vec![Op::RenameTrustBoundary {
                id: *boundary,
                name: name(n)?,
                provenance: p,
            }],
            Edit::SetTrustBoundaryMember {
                boundary,
                component,
                member,
            } => vec![if *member {
                Op::AddBoundaryComponent {
                    boundary: *boundary,
                    component: *component,
                    provenance: p,
                }
            } else {
                Op::RemoveBoundaryComponent {
                    boundary: *boundary,
                    component: *component,
                    provenance: p,
                }
            }],
            Edit::RemoveTrustBoundary { boundary } => {
                if project.trust_boundary_idx(boundary).is_none() {
                    return Err(EditError::Missing);
                }
                vec![Op::RemoveTrustBoundary { id: *boundary }]
            }

            Edit::AddDamage { id, name: n } => vec![Op::AddDamageScenario {
                id: *id,
                name: name(n)?,
                impacts: Vec::new(),
                provenance: p,
            }],
            Edit::RenameDamage { damage, name: n } => vec![Op::RenameDamageScenario {
                id: *damage,
                name: name(n)?,
                provenance: p,
            }],
            Edit::SetImpact {
                damage,
                category,
                level,
            } => {
                let cat = m
                    .impact_categories()
                    .nth(*category)
                    .ok_or(EditError::UnknownChoice)?;
                let level = level
                    .map(|i| m.levels(cat).nth(i).ok_or(EditError::UnknownLevel))
                    .transpose()?;
                vec![Op::SetImpact {
                    id: *damage,
                    category: cat,
                    level,
                    provenance: p,
                }]
            }
            Edit::RemoveDamage { damage } => {
                let d_idx = project
                    .damage_scenario_idx(damage)
                    .ok_or(EditError::Missing)?;
                let mut ops: Vec<Op> = project
                    .threat_scenarios()
                    .filter(|(_, _, t)| t.damages().contains(&d_idx))
                    .flat_map(|(_, threat, _)| {
                        let mut ops = clear_link_rationale(project, threat, Some(*damage), &p);
                        ops.push(Op::UnlinkDamage {
                            threat,
                            damage: *damage,
                            provenance: p.clone(),
                        });
                        ops
                    })
                    .collect();
                if project
                    .damage_scenario(d_idx)
                    .is_some_and(|d| !d.impact_rationale().is_empty())
                {
                    ops.push(Op::SetImpactRationale {
                        damage: *damage,
                        text: "".into(),
                        provenance: p.clone(),
                    });
                }
                ops.push(Op::RemoveDamageScenario { id: *damage });
                ops
            }

            Edit::AddThreat {
                id,
                name: n,
                asset,
                category,
            } => vec![Op::AddThreatScenario {
                id: *id,
                name: name(n)?,
                asset: *asset,
                category: m
                    .threat_categories()
                    .nth(*category)
                    .ok_or(EditError::UnknownChoice)?,
                catalog_refs: Vec::new(),
                damages: Vec::new(),
                provenance: p,
            }],
            Edit::AddThreatLeading {
                id,
                name: n,
                asset,
                category,
                damage,
            } => vec![Op::AddThreatScenario {
                id: *id,
                name: name(n)?,
                asset: *asset,
                category: m
                    .threat_categories()
                    .nth(*category)
                    .ok_or(EditError::UnknownChoice)?,
                catalog_refs: Vec::new(),
                damages: vec![*damage],
                provenance: p,
            }],
            Edit::RenameThreat { threat, name: n } => vec![Op::RenameThreatScenario {
                id: *threat,
                name: name(n)?,
                provenance: p,
            }],
            Edit::SetThreatCategory { threat, category } => vec![Op::SetThreatCategory {
                id: *threat,
                category: m
                    .threat_categories()
                    .nth(*category)
                    .ok_or(EditError::UnknownChoice)?,
                provenance: p,
            }],
            Edit::LinkDamage {
                threat,
                damage,
                linked,
            } => {
                if *linked {
                    vec![Op::LinkDamage {
                        threat: *threat,
                        damage: *damage,
                        provenance: p,
                    }]
                } else {
                    let mut ops = clear_link_rationale(project, *threat, Some(*damage), &p);
                    ops.push(Op::UnlinkDamage {
                        threat: *threat,
                        damage: *damage,
                        provenance: p,
                    });
                    ops
                }
            }
            Edit::AddCatalogRef {
                threat,
                scheme,
                text,
            } => {
                let s = m
                    .catalog_schemes()
                    .nth(*scheme)
                    .ok_or(EditError::UnknownChoice)?;
                let catalog_ref = m
                    .parse_catalog_ref(s, text.trim())
                    .map_err(|_| EditError::BadCatalogRef)?;
                vec![Op::AddCatalogRef {
                    threat: *threat,
                    catalog_ref,
                    provenance: p,
                }]
            }
            Edit::RemoveCatalogRef { threat, index } => {
                let t = project
                    .threat_scenario_idx(threat)
                    .and_then(|i| project.threat_scenario(i))
                    .ok_or(EditError::Missing)?;
                let catalog_ref = *t.catalog_refs().get(*index).ok_or(EditError::Missing)?;
                vec![Op::RemoveCatalogRef {
                    threat: *threat,
                    catalog_ref,
                    provenance: p,
                }]
            }
            Edit::SetThreatFeasibility { threat, level } => vec![Op::SetThreatFeasibility {
                threat: *threat,
                level: feasibility(project, *level)?,
                provenance: p,
            }],
            Edit::SetThreatTree { threat, tree } => vec![Op::SetThreatAttackTree {
                threat: *threat,
                tree: *tree,
                provenance: p,
            }],
            Edit::RecordFindings(records) => {
                crate::findings::record_ops(project, records, actor, now_ms)
            }
            Edit::AddRequirementRecord { kind, id, name: n } => {
                if !is_requirement_record(*kind) {
                    return Err(EditError::UnknownChoice);
                }
                vec![Op::AddElement {
                    id: *id,
                    kind: *kind,
                    name: name(n)?,
                    provenance: p,
                }]
            }
            Edit::RenameRequirementRecord { kind, id, name: n } => {
                requirement_record(project, *kind, *id)?;
                vec![Op::RenameElement {
                    id: *id,
                    name: name(n)?,
                    provenance: p,
                }]
            }
            Edit::SetRequirementItemAllocation { id, allocated } => {
                requirement_record(project, ElementKind::Requirement, *id)?;
                vec![Op::SetElementAttribute {
                    id: *id,
                    key: "allocated-item".into(),
                    value: allocated.then(|| AttrValue::Choice("yes".into())),
                    provenance: p,
                }]
            }
            Edit::SetVerificationField { id, field, value } => {
                requirement_record(project, ElementKind::Verification, *id)?;
                let (key, vocabulary) = field.definition();
                let value = value.trim();
                let value = (!value.is_empty()).then(|| {
                    if m.vocabulary(vocabulary)
                        .iter()
                        .any(|entry| &*entry.key == value)
                    {
                        AttrValue::Choice(value.into())
                    } else {
                        AttrValue::Text(value.into())
                    }
                });
                vec![Op::SetElementAttribute {
                    id: *id,
                    key: key.into(),
                    value,
                    provenance: p,
                }]
            }
            Edit::SetRequirementRecordLink {
                kind,
                id,
                target,
                linked,
            } => {
                requirement_record(project, *kind, *id)?;
                let (id, target) = (*id, *target);
                vec![if *linked {
                    Op::LinkElement {
                        id,
                        target,
                        provenance: p,
                    }
                } else {
                    Op::UnlinkElement {
                        id,
                        target,
                        provenance: p,
                    }
                }]
            }
            Edit::AddMisuseCase { id, name: n } => vec![Op::AddElement {
                id: *id,
                kind: ElementKind::MisuseCase,
                name: name(n)?,
                provenance: p,
            }],
            Edit::RenameMisuseCase { id, name: n } => {
                live_misuse_case(project, *id)?;
                vec![Op::RenameElement {
                    id: *id,
                    name: name(n)?,
                    provenance: p,
                }]
            }
            Edit::SetMisuseCaseDescription { id, text } => {
                live_misuse_case(project, *id)?;
                let trimmed = text.trim();
                let value = (!trimmed.is_empty()).then(|| AttrValue::Text(trimmed.into()));
                vec![Op::SetElementAttribute {
                    id: *id,
                    key: "description".into(),
                    value,
                    provenance: p,
                }]
            }
            Edit::RemoveMisuseCase { id } | Edit::RemoveRequirementRecord { id, .. } => {
                let el = if let Edit::RemoveRequirementRecord { kind, .. } = self {
                    requirement_record(project, *kind, *id)?
                } else {
                    live_misuse_case(project, *id)?
                };
                let mut ops = Vec::with_capacity(el.attributes().len() + el.links().len() + 1);
                for (key, _) in el.attributes() {
                    ops.push(Op::SetElementAttribute {
                        id: *id,
                        key: key.clone(),
                        value: None,
                        provenance: p.clone(),
                    });
                }
                for &target in el.links() {
                    ops.push(Op::UnlinkElement {
                        id: *id,
                        target,
                        provenance: p.clone(),
                    });
                }
                ops.push(Op::RemoveElement { id: *id });
                ops
            }
            Edit::SetMisuseCaseThreatLink { id, threat, linked } => {
                live_misuse_case(project, *id)?;
                project
                    .threat_scenario_idx(threat)
                    .ok_or(EditError::Missing)?;
                let target = aegis_model::LinkTarget::Threat(*threat);
                let op = if *linked {
                    Op::LinkElement {
                        id: *id,
                        target,
                        provenance: p,
                    }
                } else {
                    Op::UnlinkElement {
                        id: *id,
                        target,
                        provenance: p,
                    }
                };
                vec![op]
            }
            Edit::SetTreatment { threat, treatment } => vec![Op::SetRiskTreatment {
                threat: *threat,
                treatment: treatment
                    .map(|i| TREATMENTS.get(i).copied().ok_or(EditError::UnknownChoice))
                    .transpose()?,
                provenance: p,
            }],
            Edit::SetThreatGoal { threat, goal } => vec![Op::SetThreatGoal {
                threat: *threat,
                goal: *goal,
                provenance: p,
            }],
            Edit::LinkThreatGoal { threat, goal } => vec![Op::LinkThreatGoal {
                threat: *threat,
                goal: *goal,
                provenance: p,
            }],
            Edit::UnlinkThreatGoal { threat, goal } => vec![Op::UnlinkThreatGoal {
                threat: *threat,
                goal: *goal,
                provenance: p,
            }],
            Edit::SetThreatClaim { threat, claim } => vec![Op::SetThreatClaim {
                threat: *threat,
                claim: *claim,
                provenance: p,
            }],
            Edit::SetImpactRationale { damage, text } => vec![Op::SetImpactRationale {
                damage: *damage,
                text: text.trim().into(),
                provenance: p,
            }],
            Edit::SetFeasibilityRationale { threat, text } => vec![Op::SetFeasibilityRationale {
                threat: *threat,
                text: text.trim().into(),
                provenance: p,
            }],
            Edit::SetDamageLinkRationale {
                threat,
                damage,
                text,
            } => vec![Op::SetDamageLinkRationale {
                threat: *threat,
                damage: *damage,
                text: text.trim().into(),
                provenance: p,
            }],
            Edit::SetThreatScaling {
                threat,
                scales,
                reason,
            } => vec![Op::SetThreatScaling {
                threat: *threat,
                scales: *scales,
                reason: reason.trim().into(),
                provenance: p,
            }],
            Edit::SetAttackFilter { filter } => vec![Op::SetAttackFilter {
                filter: *filter,
                provenance: p,
            }],
            Edit::RemoveThreat { threat } => {
                let t = project
                    .threat_scenario_idx(threat)
                    .and_then(|i| project.threat_scenario(i))
                    .ok_or(EditError::Missing)?;
                let mut ops = Vec::new();
                if t.attack_tree().is_some() {
                    ops.push(Op::SetThreatAttackTree {
                        threat: *threat,
                        tree: None,
                        provenance: p.clone(),
                    });
                }
                if t.direct_feasibility().is_some() {
                    ops.push(Op::SetThreatFeasibility {
                        threat: *threat,
                        level: None,
                        provenance: p.clone(),
                    });
                }
                if t.treatment().is_some() {
                    ops.push(Op::SetRiskTreatment {
                        threat: *threat,
                        treatment: None,
                        provenance: p.clone(),
                    });
                }
                for &g_idx in t.goals() {
                    if let Some(goal) = project.cybersecurity_goal_id(g_idx) {
                        ops.push(Op::UnlinkThreatGoal {
                            threat: *threat,
                            goal,
                            provenance: p.clone(),
                        });
                    }
                }
                if t.claim().is_some() {
                    ops.push(Op::SetThreatClaim {
                        threat: *threat,
                        claim: None,
                        provenance: p.clone(),
                    });
                }
                if !t.feasibility_rationale().is_empty() {
                    ops.push(Op::SetFeasibilityRationale {
                        threat: *threat,
                        text: "".into(),
                        provenance: p.clone(),
                    });
                }
                if t.scales().is_some() || !t.scaling_reason().is_empty() {
                    ops.push(Op::SetThreatScaling {
                        threat: *threat,
                        scales: None,
                        reason: "".into(),
                        provenance: p.clone(),
                    });
                }
                ops.extend(clear_link_rationale(project, *threat, None, &p));
                // Elements such as misuse cases that link to the threat.
                let target = aegis_model::LinkTarget::Threat(*threat);
                for kind in ElementKind::ALL {
                    for (id, e) in project.elements(*kind) {
                        if e.links().contains(&target) {
                            ops.push(Op::UnlinkElement {
                                id,
                                target,
                                provenance: p.clone(),
                            });
                        }
                    }
                }
                ops.push(Op::RemoveThreatScenario { id: *threat });
                ops
            }

            Edit::UseFragment {
                tree,
                node,
                fragment,
            } => vec![Op::UseFragment {
                tree: *tree,
                node: *node,
                fragment: *fragment,
                provenance: p,
            }],
            Edit::UnuseFragment { tree, node } => vec![Op::UnuseFragment {
                tree: *tree,
                node: *node,
                provenance: p,
            }],
            Edit::RenameFragment { tree, name: label } => {
                let idx = project.attack_tree_idx(tree).ok_or(EditError::Missing)?;
                if project.attack_tree_role(idx) != Some(TreeRole::Fragment) {
                    return Err(EditError::Missing);
                }
                let old = project.attack_tree(idx).ok_or(EditError::Missing)?;
                vec![Op::RenameTreeNode {
                    tree: *tree,
                    id: old.id_of(old.root()).ok_or(EditError::Missing)?,
                    label: name(label)?,
                    provenance: p,
                }]
            }
            Edit::NewTree { id, root, .. } | Edit::NewFragment { id, root } => {
                let tree = AttackTree::new(
                    NodeId::new_v7(),
                    aegis_model::Node::gate(aegis_model::GateKind::Or, &*name(root)?),
                )
                .map_err(|_| EditError::EmptyName)?;
                let mut ops = vec![Op::AddAttackTree {
                    role: if matches!(self, Edit::NewFragment { .. }) {
                        TreeRole::Fragment
                    } else {
                        TreeRole::Threat
                    },
                    id: *id,
                    tree,
                    step_feasibility: Vec::new(),
                    provenance: p.clone(),
                }];
                if let Edit::NewTree {
                    threat: Some(threat),
                    ..
                } = self
                {
                    ops.push(Op::SetThreatAttackTree {
                        threat: *threat,
                        tree: Some(*id),
                        provenance: p,
                    });
                }
                ops
            }
            Edit::ReplaceTree { tree, outline } => {
                let old = project
                    .attack_tree_idx(tree)
                    .and_then(|i| project.attack_tree(i))
                    .ok_or(EditError::Missing)?;
                let parsed = parse_outline_annotated(outline, Some(old))?;
                let notes = resolve_notes(project, &parsed.notes)?;
                let mut ops = crate::tree_diff::replace_tree_ops(project, *tree, &parsed.tree, &p)?;
                note_ops(project, *tree, old, &notes, &p, &mut ops);
                ops
            }
            Edit::RemoveTree { tree } => {
                if project.attack_tree_idx(tree).is_none() {
                    return Err(EditError::Missing);
                }
                let mut ops: Vec<Op> = threats_on_tree(project, *tree)
                    .into_iter()
                    .map(|threat| Op::SetThreatAttackTree {
                        threat,
                        tree: None,
                        provenance: p.clone(),
                    })
                    .collect();
                // Take the tree apart node by node: an op carries a whole tree
                // only up to MAX_TREE_OP_NODES nodes.
                let old = project
                    .attack_tree_idx(tree)
                    .and_then(|i| project.attack_tree(i))
                    .ok_or(EditError::Missing)?;
                let root = old.root();
                let root_id = old.id_of(root).ok_or(EditError::Missing)?;
                let root_node = old.get(root).ok_or(EditError::Missing)?;
                let bare = AttackTree::new(root_id, root_node_without_children(root_node))
                    .map_err(|_| EditError::Missing)?;
                ops.extend(crate::tree_diff::replace_tree_ops(
                    project, *tree, &bare, &p,
                )?);
                if root_node.gate_kind().is_none() {
                    ops.extend(crate::tree_diff::clear_step_ops(
                        project, *tree, root_id, &p,
                    ));
                }
                ops.push(Op::RemoveAttackTree { id: *tree });
                ops
            }
            Edit::RenameTreeNode { tree, node, label } => {
                let old = project
                    .attack_tree_idx(tree)
                    .and_then(|i| project.attack_tree(i))
                    .ok_or(EditError::Missing)?;
                if old.idx_of(node).is_none() {
                    return Err(EditError::Missing);
                }
                vec![Op::RenameTreeNode {
                    tree: *tree,
                    id: *node,
                    label: name(label)?,
                    provenance: p,
                }]
            }
            Edit::SetTreeNodeGate { tree, node, gate } => {
                let old = project
                    .attack_tree_idx(tree)
                    .and_then(|i| project.attack_tree(i))
                    .ok_or(EditError::Missing)?;
                let idx = old.idx_of(node).ok_or(EditError::Missing)?;
                if old
                    .get(idx)
                    .and_then(aegis_model::Node::gate_kind)
                    .is_none()
                {
                    return Err(EditError::Missing);
                }
                vec![Op::SetTreeNodeGate {
                    tree: *tree,
                    id: *node,
                    gate: *gate,
                    provenance: p,
                }]
            }
            Edit::AddTreeChild {
                tree,
                parent,
                id,
                gate,
                label,
            } => {
                let label = name(label)?;
                let old = project
                    .attack_tree_idx(tree)
                    .and_then(|i| project.attack_tree(i))
                    .ok_or(EditError::Missing)?;
                let p_idx = old.idx_of(parent).ok_or(EditError::Missing)?;
                let p_node = old.get(p_idx).ok_or(EditError::Missing)?;
                if p_node.gate_kind().is_some() {
                    let node = match gate {
                        Some(k) => aegis_model::Node::gate(*k, label),
                        None => aegis_model::Node::step(label),
                    };
                    vec![Op::AddTreeNode {
                        tree: *tree,
                        parent: *parent,
                        id: *id,
                        node,
                        index: u32::try_from(old.len()).unwrap_or(u32::MAX),
                        position: u32::try_from(old.children(p_idx).len()).unwrap_or(u32::MAX),
                        provenance: p,
                    }]
                } else {
                    crate::tree_diff::branch_step_ops(
                        project,
                        *tree,
                        *parent,
                        *id,
                        GateKind::Or,
                        *gate,
                        label,
                        false,
                        &p,
                    )?
                }
            }
            Edit::BranchStepToGate {
                tree,
                node,
                id,
                gate,
                child_label,
            } => crate::tree_diff::branch_step_ops(
                project,
                *tree,
                *node,
                *id,
                *gate,
                None,
                name(child_label)?,
                true,
                &p,
            )?,
            Edit::InsertParentGate {
                tree,
                node,
                id,
                gate,
                label,
            } => crate::tree_diff::insert_parent_gate_ops(
                project,
                *tree,
                *node,
                *id,
                *gate,
                name(label)?,
                &p,
            )?,
            Edit::AddSiblingNode {
                tree,
                node,
                id,
                gate,
                label,
            } => {
                let label = name(label)?;
                let old = project
                    .attack_tree_idx(tree)
                    .and_then(|i| project.attack_tree(i))
                    .ok_or(EditError::Missing)?;
                let n_idx = old.idx_of(node).ok_or(EditError::Missing)?;
                let owner_idx = old.owner(n_idx).ok_or(EditError::Missing)?;
                let owner_id = old.id_of(owner_idx).ok_or(EditError::Missing)?;
                let pos = old
                    .children(owner_idx)
                    .iter()
                    .position(|c| *c == n_idx)
                    .map_or(old.children(owner_idx).len(), |i| i + 1);
                let new_node = match gate {
                    Some(k) => aegis_model::Node::gate(*k, label),
                    None => aegis_model::Node::step(label),
                };
                vec![Op::AddTreeNode {
                    tree: *tree,
                    parent: owner_id,
                    id: *id,
                    node: new_node,
                    index: u32::try_from(old.len()).unwrap_or(u32::MAX),
                    position: u32::try_from(pos).unwrap_or(u32::MAX),
                    provenance: p,
                }]
            }
            Edit::MoveTreeNode { tree, node, delta } => {
                crate::tree_diff::move_node_ops(project, *tree, *node, *delta, &p)?
            }
            Edit::RemoveTreeNode { tree, node } => {
                crate::tree_diff::remove_node_ops(project, *tree, *node, &p)?
            }

            Edit::InsertLibraryItem {
                pack,
                item,
                mode,
                options,
            } => crate::library::insert_ops(project, pack, *item, mode, options, actor, now_ms)?,
            Edit::DeriveSystem {
                pack,
                item,
                id,
                name,
                language,
            } => crate::templates::derive_ops(
                project, pack, *item, *id, name, actor, now_ms, *language,
            )?,
            Edit::DeriveIntoSystem {
                pack,
                item,
                system,
                language,
            } => crate::templates::derive_into_ops(
                project, pack, *item, *system, actor, now_ms, *language,
            )?,
            Edit::DetachBase { system } => crate::templates::detach_ops(project, *system, &p)?,
            Edit::ResetToBase { link, field } => {
                crate::base::reset_ops(project, *link, *field, &p)?
            }
            Edit::ReaddBasePart {
                pack,
                link,
                language,
            } => crate::base::readd_part_ops(project, pack, *link, &p, *language)?,
            Edit::ResetOwnTreeStep { tree, node } => {
                crate::base::reset_own_step_ops(project, *tree, *node, &p)?
            }
            Edit::ApplyBaseReview {
                pack,
                system,
                take_base,
                language,
            } => crate::base::review_ops(project, pack, *system, take_base, &p, *language)?,
            Edit::MarkReviewed { tree, node } => vec![Op::SetReviewMark {
                tree: *tree,
                node: *node,
                marked: false,
                provenance: p,
            }],
            Edit::AddControl { id, name: n } => vec![Op::AddSecurityControl {
                id: *id,
                name: name(n)?,
                provenance: p,
            }],
            Edit::RenameControl { control, name: n } => vec![Op::RenameSecurityControl {
                id: *control,
                name: name(n)?,
                provenance: p,
            }],
            Edit::SetControlStatus { control, status } => vec![Op::SetControlStatus {
                control: *control,
                status: *status,
                provenance: p,
            }],
            Edit::SetControlBypass { control, tree } => vec![Op::SetControlBypass {
                control: *control,
                tree: *tree,
                provenance: p,
            }],
            Edit::CreateBypassFromSelection {
                control,
                source,
                id,
            } => {
                project
                    .security_control_idx(control)
                    .ok_or(EditError::Missing)?;
                let (src_tree, src_node) = match source {
                    Selection::TreeNode(t, n) => (*t, *n),
                    Selection::Tree(t) => {
                        let tree = project
                            .attack_tree_idx(t)
                            .and_then(|i| project.attack_tree(i))
                            .ok_or(EditError::Missing)?;
                        (*t, tree.id_of(tree.root()).ok_or(EditError::Missing)?)
                    }
                    _ => return Err(EditError::Missing),
                };
                let plan = crate::fragments::copy_subtree(
                    project,
                    src_tree,
                    src_node,
                    crate::fragments::CopyMode::PreserveReferences,
                )?;
                let mut ops = plan.new_tree_ops(*id, TreeRole::Fragment, &p)?;
                ops.push(Op::SetControlBypass {
                    control: *control,
                    tree: Some(*id),
                    provenance: p,
                });
                ops
            }
            Edit::ApplyControl { control, target } => {
                let kind = project
                    .security_control_idx(control)
                    .and_then(|i| project.security_control(i))
                    .and_then(aegis_model::SecurityControl::kind);
                if let Some(kind) = kind
                    && !project.control_kind_fits(kind, *target)
                {
                    return Err(preset_fit_error(project, kind, *target));
                }
                vec![Op::ApplyControl {
                    control: *control,
                    target: *target,
                    provenance: p,
                }]
            }
            Edit::AddPresetSetting {
                id,
                kind,
                name: n,
                target,
            } => {
                let kind = m
                    .control_kinds()
                    .nth(*kind)
                    .ok_or(EditError::UnknownChoice)?;
                if !project.control_kind_fits(kind, *target) {
                    return Err(preset_fit_error(project, kind, *target));
                }
                let mut ops = vec![
                    Op::AddSecurityControl {
                        id: *id,
                        name: name(n)?,
                        provenance: p.clone(),
                    },
                    Op::SetControlKind {
                        control: *id,
                        kind: Some(kind),
                        provenance: p.clone(),
                    },
                ];
                for rule in m.control_kind_rules(kind) {
                    ops.push(Op::SetControlRule {
                        control: *id,
                        attack_type: rule.attack_type(),
                        ceiling: Some(rule.ceiling()),
                        provenance: p.clone(),
                    });
                }
                ops.push(Op::ApplyControl {
                    control: *id,
                    target: *target,
                    provenance: p,
                });
                ops
            }
            Edit::UsePackValues { control } => {
                let ctrl = project
                    .security_control_idx(control)
                    .and_then(|i| project.security_control(i))
                    .ok_or(EditError::Missing)?;
                let Some(kind) = ctrl.kind() else {
                    return Ok(Vec::new());
                };
                let preset = m.control_kind_rules(kind);
                let want = |t| {
                    preset
                        .iter()
                        .find(|r| r.attack_type() == t)
                        .map(aegis_model::ControlRule::ceiling)
                };
                let mut ops = Vec::new();
                for t in m.attack_types() {
                    if ctrl.rule_for(t).is_some() && want(t).is_none() {
                        ops.push(Op::SetControlRule {
                            control: *control,
                            attack_type: t,
                            ceiling: None,
                            provenance: p.clone(),
                        });
                    }
                }
                for t in m.attack_types() {
                    if let Some(level) = want(t)
                        && ctrl.rule_for(t) != Some(level)
                    {
                        ops.push(Op::SetControlRule {
                            control: *control,
                            attack_type: t,
                            ceiling: Some(level),
                            provenance: p.clone(),
                        });
                    }
                }
                ops
            }
            Edit::UnapplyControl { control, target } => vec![Op::UnapplyControl {
                control: *control,
                target: *target,
                provenance: p,
            }],
            Edit::SetControlRule {
                control,
                attack_type,
                level,
            } => vec![Op::SetControlRule {
                control: *control,
                attack_type: m
                    .attack_types()
                    .nth(*attack_type)
                    .ok_or(EditError::UnknownChoice)?,
                ceiling: feasibility(project, *level)?,
                provenance: p,
            }],
            Edit::AddCustomSetting {
                id,
                name: n,
                target,
                rules,
            } => {
                let n = name(n)?;
                let mut ops = vec![Op::AddSecurityControl {
                    id: *id,
                    name: n,
                    provenance: p.clone(),
                }];
                for &(at_pos, lvl_pos) in rules {
                    let attack_type = m
                        .attack_types()
                        .nth(at_pos)
                        .ok_or(EditError::UnknownChoice)?;
                    let lvl = feasibility(project, Some(lvl_pos))?;
                    ops.push(Op::SetControlRule {
                        control: *id,
                        attack_type,
                        ceiling: lvl,
                        provenance: p.clone(),
                    });
                }
                ops.push(Op::ApplyControl {
                    control: *id,
                    target: *target,
                    provenance: p,
                });
                ops
            }
            Edit::RemoveControl { control } => {
                let c_idx = project
                    .security_control_idx(control)
                    .ok_or(EditError::Missing)?;
                let ctrl = project.security_control(c_idx).ok_or(EditError::Missing)?;
                let mut ops = Vec::new();
                for target in project.control_targets(c_idx) {
                    ops.push(Op::UnapplyControl {
                        control: *control,
                        target,
                        provenance: p.clone(),
                    });
                }
                for rule in ctrl.rules() {
                    ops.push(Op::SetControlRule {
                        control: *control,
                        attack_type: rule.attack_type(),
                        ceiling: None,
                        provenance: p.clone(),
                    });
                }
                for (t_idx, tree_id, tree) in project.attack_trees() {
                    for (n_idx, node_id, _) in tree.iter() {
                        if project
                            .step_mitigations(t_idx, n_idx)
                            .iter()
                            .any(|s| s.control() == c_idx)
                        {
                            ops.push(Op::SetStepMitigation {
                                tree: tree_id,
                                node: node_id,
                                control: *control,
                                feasibility: None,
                                provenance: p.clone(),
                            });
                        }
                    }
                }
                for (_, goal_id, goal) in project.cybersecurity_goals() {
                    if goal.controls().contains(&c_idx) {
                        ops.push(Op::UnlinkGoalControl {
                            goal: goal_id,
                            control: *control,
                            provenance: p.clone(),
                        });
                    }
                }
                if ctrl.kind().is_some() {
                    ops.push(Op::SetControlKind {
                        control: *control,
                        kind: None,
                        provenance: p.clone(),
                    });
                }
                if ctrl.status() != aegis_model::ControlStatus::Planned {
                    ops.push(Op::SetControlStatus {
                        control: *control,
                        status: aegis_model::ControlStatus::Planned,
                        provenance: p.clone(),
                    });
                }
                if ctrl.bypass().is_some() {
                    ops.push(Op::SetControlBypass {
                        control: *control,
                        tree: None,
                        provenance: p.clone(),
                    });
                }
                ops.push(Op::RemoveSecurityControl { id: *control });
                ops
            }
            Edit::AddGoal { id, name: n } => vec![Op::AddCybersecurityGoal {
                id: *id,
                name: name(n)?,
                controls: Vec::new(),
                provenance: p,
            }],
            Edit::AddGoalFor {
                id,
                name: n,
                control,
            } => vec![Op::AddCybersecurityGoal {
                id: *id,
                name: name(n)?,
                controls: vec![*control],
                provenance: p,
            }],
            Edit::RenameGoal { goal, name: n } => vec![Op::RenameCybersecurityGoal {
                id: *goal,
                name: name(n)?,
                provenance: p,
            }],
            Edit::LinkGoalControl {
                goal,
                control,
                linked,
            } => vec![if *linked {
                Op::LinkGoalControl {
                    goal: *goal,
                    control: *control,
                    provenance: p,
                }
            } else {
                Op::UnlinkGoalControl {
                    goal: *goal,
                    control: *control,
                    provenance: p,
                }
            }],
            Edit::AddCondition { id, name: n } => vec![Op::AddCondition {
                id: *id,
                name: name(n)?,
                description: "".into(),
                present: true,
                provenance: p,
            }],
            Edit::RenameCondition { condition, name: n } => {
                project.condition_idx(condition).ok_or(EditError::Missing)?;
                vec![Op::RenameCondition {
                    id: *condition,
                    name: name(n)?,
                    provenance: p,
                }]
            }
            Edit::SetConditionPresent { condition, present } => {
                project.condition_idx(condition).ok_or(EditError::Missing)?;
                vec![Op::SetConditionPresent {
                    id: *condition,
                    present: *present,
                    provenance: p,
                }]
            }
            Edit::SetConditionLink {
                element,
                condition,
                linked,
            } => vec![if *linked {
                Op::NeedCondition {
                    element: *element,
                    condition: *condition,
                    provenance: p,
                }
            } else {
                Op::UnneedCondition {
                    element: *element,
                    condition: *condition,
                    provenance: p,
                }
            }],
            Edit::SetStepConditionLink {
                tree,
                node,
                condition,
                linked,
            } => vec![if *linked {
                Op::NeedStepCondition {
                    tree: *tree,
                    node: *node,
                    condition: *condition,
                    provenance: p,
                }
            } else {
                Op::UnneedStepCondition {
                    tree: *tree,
                    node: *node,
                    condition: *condition,
                    provenance: p,
                }
            }],
            Edit::RemoveCondition { condition } => {
                let idx = project.condition_idx(condition).ok_or(EditError::Missing)?;
                let mut ops = Vec::new();
                // Answer attributes of systems made from a template (job 211).
                let text = condition.to_string();
                for (system, el) in project.elements(ElementKind::System) {
                    for (key, value) in el.attributes() {
                        if key.starts_with("ip-")
                            && matches!(value, aegis_model::AttrValue::Text(t) if **t == *text)
                        {
                            ops.push(Op::SetElementAttribute {
                                id: system,
                                key: key.clone(),
                                value: None,
                                provenance: p.clone(),
                            });
                        }
                    }
                }
                for (element, list) in condition_needers(project) {
                    if list.contains(&idx) {
                        ops.push(Op::UnneedCondition {
                            element,
                            condition: *condition,
                            provenance: p.clone(),
                        });
                    }
                }
                for (_, tree, t) in project.attack_trees() {
                    for (_, node, _) in t.iter() {
                        if project.step_condition_link_ids(tree, node).contains(&idx) {
                            ops.push(Op::UnneedStepCondition {
                                tree,
                                node,
                                condition: *condition,
                                provenance: p.clone(),
                            });
                        }
                    }
                }
                ops.push(Op::RemoveCondition { id: *condition });
                ops
            }
            Edit::AddParty { id, name: n, kind } => vec![Op::AddParty {
                id: *id,
                name: name(n)?,
                kind: *kind,
                provenance: p,
            }],
            Edit::RenameParty { party, name: n } => {
                project.party_idx(party).ok_or(EditError::Missing)?;
                vec![Op::RenameParty {
                    id: *party,
                    name: name(n)?,
                    provenance: p,
                }]
            }
            Edit::SetPartyKind { party, kind } => {
                project.party_idx(party).ok_or(EditError::Missing)?;
                vec![Op::SetPartyKind {
                    id: *party,
                    kind: *kind,
                    provenance: p,
                }]
            }
            Edit::RemoveParty { party } => {
                let idx = project.party_idx(party).ok_or(EditError::Missing)?;
                let goals = project
                    .cybersecurity_goals()
                    .filter(|(_, _, g)| g.responsible().contains(&idx))
                    .map(|(_, goal, _)| Op::UnlinkGoalParty {
                        goal,
                        party: *party,
                        provenance: p.clone(),
                    });
                let claims = project
                    .cybersecurity_claims()
                    .filter(|(_, _, c)| c.responsible().contains(&idx))
                    .map(|(_, claim, _)| Op::UnlinkClaimParty {
                        claim,
                        party: *party,
                        provenance: p.clone(),
                    });
                goals
                    .chain(claims)
                    .chain([Op::RemoveParty { id: *party }])
                    .collect()
            }
            Edit::LinkGoalParty {
                goal,
                party,
                linked,
            } => vec![if *linked {
                Op::LinkGoalParty {
                    goal: *goal,
                    party: *party,
                    provenance: p,
                }
            } else {
                Op::UnlinkGoalParty {
                    goal: *goal,
                    party: *party,
                    provenance: p,
                }
            }],
            Edit::LinkClaimParty {
                claim,
                party,
                linked,
            } => vec![if *linked {
                Op::LinkClaimParty {
                    claim: *claim,
                    party: *party,
                    provenance: p,
                }
            } else {
                Op::UnlinkClaimParty {
                    claim: *claim,
                    party: *party,
                    provenance: p,
                }
            }],
            Edit::RemoveGoal { goal } => {
                let g_idx = project
                    .cybersecurity_goal_idx(goal)
                    .ok_or(EditError::Missing)?;
                let mut ops: Vec<Op> = project
                    .threat_scenarios()
                    .filter(|(_, _, t)| t.goals().contains(&g_idx))
                    .map(|(_, threat, _)| Op::UnlinkThreatGoal {
                        threat,
                        goal: *goal,
                        provenance: p.clone(),
                    })
                    .collect();
                // Unlink responsible parties first, so undo restores them.
                let g = project
                    .cybersecurity_goal(g_idx)
                    .ok_or(EditError::Missing)?;
                ops.extend(
                    g.responsible()
                        .iter()
                        .filter_map(|&i| project.party_id(i))
                        .map(|party| Op::UnlinkGoalParty {
                            goal: *goal,
                            party,
                            provenance: p.clone(),
                        }),
                );
                ops.push(Op::RemoveCybersecurityGoal { id: *goal });
                ops
            }
            Edit::AddClaim { id, name: n } => vec![Op::AddCybersecurityClaim {
                id: *id,
                name: name(n)?,
                provenance: p,
            }],
            Edit::AddClaimFor {
                id,
                name: n,
                assumption,
            } => {
                project
                    .assumption_idx(assumption)
                    .ok_or(EditError::Missing)?;
                vec![
                    Op::AddCybersecurityClaim {
                        id: *id,
                        name: name(n)?,
                        provenance: p.clone(),
                    },
                    Op::LinkClaimAssumption {
                        claim: *id,
                        assumption: *assumption,
                        provenance: p,
                    },
                ]
            }
            Edit::RenameClaim { claim, name: n } => vec![Op::RenameCybersecurityClaim {
                id: *claim,
                name: name(n)?,
                provenance: p,
            }],
            Edit::RemoveClaim { claim } => {
                let c_idx = project
                    .cybersecurity_claim_idx(claim)
                    .ok_or(EditError::Missing)?;
                let mut ops: Vec<Op> = project
                    .threat_scenarios()
                    .filter(|(_, _, t)| t.claim() == Some(c_idx))
                    .map(|(_, threat, _)| Op::SetThreatClaim {
                        threat,
                        claim: None,
                        provenance: p.clone(),
                    })
                    .collect();
                // Unlink responsible parties first, so undo restores them.
                let c = project
                    .cybersecurity_claim(c_idx)
                    .ok_or(EditError::Missing)?;
                ops.extend(
                    c.responsible()
                        .iter()
                        .filter_map(|&i| project.party_id(i))
                        .map(|party| Op::UnlinkClaimParty {
                            claim: *claim,
                            party,
                            provenance: p.clone(),
                        }),
                );
                ops.extend(
                    c.assumptions()
                        .iter()
                        .filter_map(|&i| project.assumption_id(i))
                        .map(|assumption| Op::UnlinkClaimAssumption {
                            claim: *claim,
                            assumption,
                            provenance: p.clone(),
                        }),
                );
                ops.push(Op::RemoveCybersecurityClaim { id: *claim });
                ops
            }
            Edit::AddAssumption { id, name: n, holds } => vec![Op::AddAssumption {
                id: *id,
                name: name(n)?,
                holds: *holds,
                provenance: p,
            }],
            Edit::RenameAssumption {
                assumption,
                name: n,
            } => vec![Op::RenameAssumption {
                id: *assumption,
                name: name(n)?,
                provenance: p,
            }],
            Edit::SetAssumptionHolds { assumption, holds } => vec![Op::SetAssumptionHolds {
                id: *assumption,
                holds: *holds,
                provenance: p,
            }],
            Edit::RemoveAssumption { assumption } => {
                let a_idx = project
                    .assumption_idx(assumption)
                    .ok_or(EditError::Missing)?;
                let a = project.assumption(a_idx).ok_or(EditError::Missing)?;
                let mut ops: Vec<Op> = project
                    .cybersecurity_claims()
                    .filter(|(_, _, c)| c.assumptions().contains(&a_idx))
                    .map(|(_, claim, _)| Op::UnlinkClaimAssumption {
                        claim,
                        assumption: *assumption,
                        provenance: p.clone(),
                    })
                    .collect();
                if !a.excludes_trees().is_empty() || !a.excludes_steps().is_empty() {
                    ops.push(Op::SetAssumptionExcludes {
                        id: *assumption,
                        trees: Vec::new(),
                        steps: Vec::new(),
                        provenance: p.clone(),
                    });
                }
                ops.push(Op::RemoveAssumption { id: *assumption });
                ops
            }
            Edit::SetAssumptionExclude {
                assumption,
                target,
                excluded,
            } => set_assumption_exclude_ops(project, *assumption, *target, *excluded, p)?,
            Edit::LinkClaimAssumption {
                claim,
                assumption,
                linked,
            } => {
                let (claim, assumption, provenance) = (*claim, *assumption, p);
                vec![if *linked {
                    Op::LinkClaimAssumption {
                        claim,
                        assumption,
                        provenance,
                    }
                } else {
                    Op::UnlinkClaimAssumption {
                        claim,
                        assumption,
                        provenance,
                    }
                }]
            }
            Edit::DuplicateComponent { id, source, suffix } => {
                let c = project
                    .component_idx(source)
                    .and_then(|i| project.component(i))
                    .ok_or(EditError::Missing)?;
                let parent = c.parent().and_then(|i| project.component_id(i));
                vec![Op::AddComponent {
                    id: *id,
                    name: name(&copy_name(c.name(), suffix))?,
                    parent,
                    provenance: p,
                }]
            }
            Edit::DuplicateInterface { id, source, suffix } => {
                let i = project
                    .interface_idx(source)
                    .and_then(|x| project.interface(x))
                    .ok_or(EditError::Missing)?;
                let component = project
                    .component_id(i.component())
                    .ok_or(EditError::Missing)?;
                vec![Op::AddInterface {
                    id: *id,
                    name: name(&copy_name(i.name(), suffix))?,
                    component,
                    kind: i.kind(),
                    provenance: p,
                }]
            }
            Edit::DuplicateDataFlow { id, source, suffix } => {
                let df = project
                    .data_flow_idx(source)
                    .and_then(|x| project.data_flow(x))
                    .ok_or(EditError::Missing)?;
                let from = project.component_id(df.from()).ok_or(EditError::Missing)?;
                let to = project.component_id(df.to()).ok_or(EditError::Missing)?;
                let interface = df.interface().and_then(|x| project.interface_id(x));
                vec![Op::AddDataFlow {
                    id: *id,
                    name: name(&copy_name(df.name(), suffix))?,
                    from,
                    to,
                    interface,
                    provenance: p,
                }]
            }
            Edit::DuplicateTrustBoundary { id, source, suffix } => {
                let tb = project
                    .trust_boundary_idx(source)
                    .and_then(|x| project.trust_boundary(x))
                    .ok_or(EditError::Missing)?;
                vec![Op::AddTrustBoundary {
                    id: *id,
                    name: name(&copy_name(tb.name(), suffix))?,
                    components: Vec::new(),
                    provenance: p,
                }]
            }
            Edit::DuplicateAsset { id, source, suffix } => {
                let a = project
                    .asset_idx(source)
                    .and_then(|x| project.asset(x))
                    .ok_or(EditError::Missing)?;
                let properties = a.properties();
                if properties.is_empty() {
                    return Err(EditError::NoProperties);
                }
                vec![Op::AddAsset {
                    id: *id,
                    name: name(&copy_name(a.name(), suffix))?,
                    properties,
                    provenance: p,
                }]
            }
            Edit::DuplicateDamage { id, source, suffix } => {
                let d = project
                    .damage_scenario_idx(source)
                    .and_then(|x| project.damage_scenario(x))
                    .ok_or(EditError::Missing)?;
                let impacts: Vec<_> = d
                    .impacts()
                    .filter_map(|(category, level)| level.map(|l| (category, l)))
                    .collect();
                vec![Op::AddDamageScenario {
                    id: *id,
                    name: name(&copy_name(d.name(), suffix))?,
                    impacts,
                    provenance: p,
                }]
            }
            Edit::DuplicateThreat { id, source, suffix } => {
                let t = project
                    .threat_scenario_idx(source)
                    .and_then(|x| project.threat_scenario(x))
                    .ok_or(EditError::Missing)?;
                let asset = project.asset_id(t.asset()).ok_or(EditError::Missing)?;
                vec![Op::AddThreatScenario {
                    id: *id,
                    name: name(&copy_name(t.name(), suffix))?,
                    asset,
                    category: t.category(),
                    catalog_refs: Vec::new(),
                    damages: Vec::new(),
                    provenance: p,
                }]
            }
            Edit::DuplicateControl { id, source, suffix } => {
                let c = project
                    .security_control_idx(source)
                    .and_then(|x| project.security_control(x))
                    .ok_or(EditError::Missing)?;
                let mut ops = vec![Op::AddSecurityControl {
                    id: *id,
                    name: name(&copy_name(c.name(), suffix))?,
                    provenance: p.clone(),
                }];
                if let Some(kind) = c.kind() {
                    ops.push(Op::SetControlKind {
                        control: *id,
                        kind: Some(kind),
                        provenance: p.clone(),
                    });
                }
                for rule in c.rules() {
                    ops.push(Op::SetControlRule {
                        control: *id,
                        attack_type: rule.attack_type(),
                        ceiling: Some(rule.ceiling()),
                        provenance: p.clone(),
                    });
                }
                ops
            }
            Edit::DuplicateGoal { id, source, suffix } => {
                let g = project
                    .cybersecurity_goal_idx(source)
                    .and_then(|x| project.cybersecurity_goal(x))
                    .ok_or(EditError::Missing)?;
                vec![Op::AddCybersecurityGoal {
                    id: *id,
                    name: name(&copy_name(g.name(), suffix))?,
                    controls: Vec::new(),
                    provenance: p,
                }]
            }
            Edit::DuplicateClaim { id, source, suffix } => {
                let c = project
                    .cybersecurity_claim_idx(source)
                    .and_then(|x| project.cybersecurity_claim(x))
                    .ok_or(EditError::Missing)?;
                vec![Op::AddCybersecurityClaim {
                    id: *id,
                    name: name(&copy_name(c.name(), suffix))?,
                    provenance: p,
                }]
            }
        };
        Ok(clear_descriptions_before_removal(project, ops, &clearing))
    }

    /// Whether this edit sets a value to what it already is. Such an edit
    /// sends no op, so nothing the user did not change reaches the op log
    /// (UI principle 8), and a bulk edit counts only the elements it changes
    /// (UI-04). An edit whose element or choice is missing is not unchanged:
    /// `to_ops` reports that error.
    fn unchanged(&self, project: &Project) -> bool {
        let m = project.methodology();
        let assumption_of = |id: &AssumptionId| {
            project
                .assumption_idx(id)
                .and_then(|i| project.assumption(i))
        };
        let threat = |id: &ThreatId| {
            project
                .threat_scenario_idx(id)
                .and_then(|i| project.threat_scenario(i))
        };
        let shared = |id: &SharedStepId| {
            project
                .shared_step_idx(id)
                .and_then(|i| project.shared_step(i))
        };
        match self {
            Edit::SetAssetProperty {
                asset,
                property,
                on,
            } => {
                let a = project.asset_idx(asset).and_then(|i| project.asset(i));
                match (a, m.properties().nth(*property)) {
                    (Some(a), Some(prop)) => a.properties().contains(prop) == *on,
                    _ => false,
                }
            }
            Edit::SetAssetProperties { asset, properties } => {
                let Some(a) = project.asset_idx(asset).and_then(|i| project.asset(i)) else {
                    return false;
                };
                let mut set = PropertySet::default();
                for &i in properties {
                    let Some(prop) = m.properties().nth(i) else {
                        return false;
                    };
                    set = set.with(prop);
                }
                !set.is_empty() && a.properties() == set
            }
            Edit::SetImpact {
                damage,
                category,
                level,
            } => {
                let d = project
                    .damage_scenario_idx(damage)
                    .and_then(|i| project.damage_scenario(i));
                let (Some(d), Some(cat)) = (d, m.impact_categories().nth(*category)) else {
                    return false;
                };
                match level {
                    None => d.impact(cat).is_none(),
                    Some(i) => m
                        .levels(cat)
                        .nth(*i)
                        .is_some_and(|want| d.impact(cat) == Some(want)),
                }
            }
            Edit::SetTreatment {
                threat: id,
                treatment,
            } => {
                let Some(t) = threat(id) else { return false };
                match treatment {
                    None => t.treatment().is_none(),
                    Some(i) => TREATMENTS
                        .get(*i)
                        .is_some_and(|want| t.treatment() == Some(*want)),
                }
            }
            Edit::SetThreatGoal { threat: id, goal } => threat(id)
                .is_some_and(|t| t.goal().and_then(|g| project.cybersecurity_goal_id(g)) == *goal),
            Edit::SetThreatClaim { threat: id, claim } => threat(id).is_some_and(|t| {
                t.claim().and_then(|c| project.cybersecurity_claim_id(c)) == *claim
            }),
            Edit::SetThreatScaling {
                threat: id,
                scales,
                reason,
            } => threat(id)
                .is_some_and(|t| t.scales() == *scales && t.scaling_reason() == reason.trim()),
            Edit::SetFeasibilityRationale { threat: id, text } => {
                threat(id).is_some_and(|t| t.feasibility_rationale() == text.trim())
            }
            Edit::SetDamageLinkRationale {
                threat: id,
                damage,
                text,
            } => threat(id).is_some_and(|t| {
                project
                    .damage_scenario_idx(damage)
                    .is_some_and(|i| t.damage_rationale(i) == text.trim())
            }),
            Edit::SetImpactRationale { damage, text } => project
                .damage_scenario_idx(damage)
                .and_then(|i| project.damage_scenario(i))
                .is_some_and(|d| d.impact_rationale() == text.trim()),
            Edit::RenameSystem { system, name } => project
                .element(*system)
                .is_some_and(|e| e.kind() == ElementKind::System && e.name() == name.trim()),
            Edit::RenameFunction { function, name } => project
                .element(*function)
                .is_some_and(|e| e.kind() == ElementKind::Function && e.name() == name.trim()),
            Edit::SetProjectListField {
                list,
                id,
                field,
                text,
            } => {
                let Ok(el) = live_project_list_row(project, *list, *id) else {
                    return false;
                };
                let Ok(key) = project_list_attr_key(*list, *field) else {
                    return false;
                };
                let trimmed = text.trim();
                match key {
                    None => !trimmed.is_empty() && el.name() == trimmed,
                    Some(key) if trimmed.is_empty() => el.attribute(key).is_none(),
                    Some(key) => {
                        matches!(el.attribute(key), Some(AttrValue::Text(v)) if v.as_ref() == trimmed)
                    }
                }
            }
            Edit::MoveToSystem { components, system } => {
                move_targets(project, components, *system).is_ok_and(|v| v.is_empty())
            }
            Edit::LinkToSystem { system, target } => {
                live_system(project, *system).is_ok_and(|e| e.links().contains(target))
            }
            Edit::UnlinkFromSystem { system, target } => {
                live_system(project, *system).is_ok_and(|e| !e.links().contains(target))
            }
            Edit::SetSystemKind { system, external } => {
                live_system(project, *system).is_ok()
                    && crate::systems::is_external(project, *system) == *external
            }
            Edit::RenameParty { party, name } => project
                .party_idx(party)
                .and_then(|i| project.party(i))
                .is_some_and(|x| x.name() == name.trim()),
            Edit::SetPartyKind { party, kind } => project
                .party_idx(party)
                .and_then(|i| project.party(i))
                .is_some_and(|x| x.kind() == *kind),
            Edit::RenameCondition { condition, name } => project
                .condition_idx(condition)
                .and_then(|i| project.condition(i))
                .is_some_and(|c| c.name() == name.trim()),
            Edit::SetConditionPresent { condition, present } => project
                .condition_idx(condition)
                .and_then(|i| project.condition(i))
                .is_some_and(|c| c.present() == *present),
            Edit::RenameAssumption { assumption, name } => {
                assumption_of(assumption).is_some_and(|a| a.name() == name.trim())
            }
            Edit::SetAssumptionHolds { assumption, holds } => {
                assumption_of(assumption).is_some_and(|a| a.holds() == *holds)
            }
            Edit::SetAssumptionExclude {
                assumption,
                target,
                excluded,
            } => assumption_of(assumption).is_some_and(|a| match *target {
                Selection::Tree(tid) => project
                    .attack_tree_idx(&tid)
                    .is_some_and(|i| a.excludes_trees().contains(&i) == *excluded),
                Selection::TreeNode(tree, node) => step_ref(project, tree, node)
                    .is_ok_and(|sr| a.excludes_steps().contains(&sr) == *excluded),
                _ => false,
            }),
            Edit::LinkClaimAssumption {
                claim,
                assumption,
                linked,
            } => project
                .cybersecurity_claim_idx(claim)
                .and_then(|i| project.cybersecurity_claim(i))
                .zip(project.assumption_idx(assumption))
                .is_some_and(|(c, a_idx)| c.assumptions().contains(&a_idx) == *linked),
            Edit::RemoveAssumption { assumption } => project.assumption_idx(assumption).is_none(),
            Edit::RenameSharedStep { shared_step, name } => {
                shared(shared_step).is_some_and(|s| s.name() == name.trim())
            }
            Edit::RemoveSharedStep { .. } => false,
            Edit::UseSharedStep {
                tree,
                node,
                shared_step,
            } => linked_shared_step(project, *tree, *node) == Some(*shared_step),
            Edit::UnuseSharedStep { .. } => false,
            Edit::SetSharedStepFeasibility { shared_step, level } => {
                shared(shared_step).is_some_and(|s| s.feasibility() == *level)
            }
            Edit::SetSharedStepFactor {
                shared_step,
                factor,
                level,
            } => shared(shared_step).is_some_and(|s| s.factor(*factor) == *level),
            Edit::SetSharedStepVia { shared_step, via } => project
                .shared_step_idx(shared_step)
                .is_some_and(|i| project.shared_step_via(i) == *via),
            Edit::SetSharedStepAttackType {
                shared_step,
                attack_type,
            } => shared(shared_step).is_some_and(|s| s.attack_type() == *attack_type),
            Edit::SetSharedStepAttackerType {
                shared_step,
                attacker_type,
            } => shared(shared_step).is_some_and(|s| s.attacker_type() == *attacker_type),
            Edit::UseFragment {
                tree,
                node,
                fragment,
            } => project
                .attack_tree_idx(tree)
                .and_then(|t| Some((t, project.attack_tree(t)?.idx_of(node)?)))
                .is_some_and(|(t, n)| project.step_fragment_id(t, n) == Some(*fragment)),
            Edit::RenameFragment { tree, name } => project
                .attack_tree_idx(tree)
                .filter(|&t| project.attack_tree_role(t) == Some(TreeRole::Fragment))
                .and_then(|t| project.attack_tree(t))
                .and_then(|t| t.get(t.root()))
                .is_some_and(|n| n.label() == name.trim()),
            Edit::SetAttackFilter { filter } => project.attack_filter() == filter,
            Edit::SetExternalRefs { target, refs } => {
                project.external_refs(*target) == trimmed_refs(refs)
            }
            Edit::SetTraceLink { from, to, kind } => match (project.trace_link(*from, *to), kind) {
                (None, None) => true,
                (Some(link), Some(kind)) => {
                    *link.kind == *kind.trim() && !project.is_suspect(*from, *to)
                }
                _ => false,
            },
            Edit::SetControlBypass { control, tree } => project
                .security_control_idx(control)
                .and_then(|i| project.security_control(i))
                .is_some_and(|c| c.bypass().and_then(|t| project.attack_tree_id(t)) == *tree),
            Edit::CreateBypassFromSelection { .. } => false,
            Edit::RenameRequirementRecord { kind, id, name } => {
                requirement_record(project, *kind, *id).is_ok_and(|e| e.name() == name.trim())
            }
            Edit::SetRequirementItemAllocation { id, allocated } => {
                requirement_record(project, ElementKind::Requirement, *id).is_ok_and(|e| {
                    match e.attribute("allocated-item") {
                        Some(AttrValue::Choice(v)) if &**v == "yes" => *allocated,
                        None => !*allocated,
                        _ => false,
                    }
                })
            }
            Edit::SetVerificationField { id, field, value } => {
                requirement_record(project, ElementKind::Verification, *id).is_ok_and(|e| {
                    let value = value.trim();
                    match e.attribute(field.definition().0) {
                        Some(AttrValue::Text(s) | AttrValue::Choice(s) | AttrValue::Level(s)) => {
                            !value.is_empty() && s.as_ref() == value
                        }
                        None => value.is_empty(),
                        _ => false,
                    }
                })
            }
            Edit::RenameMisuseCase { id, name } => project
                .element(*id)
                .filter(|e| e.kind() == ElementKind::MisuseCase)
                .is_some_and(|e| e.name() == name.trim()),
            Edit::SetMisuseCaseDescription { id, text } => project
                .element(*id)
                .filter(|e| e.kind() == ElementKind::MisuseCase)
                .is_some_and(|e| {
                    let current = match e.attribute("description") {
                        Some(AttrValue::Text(s)) => s.as_ref(),
                        _ => "",
                    };
                    current == text.trim()
                }),
            Edit::SetMisuseCaseThreatLink { id, threat, linked } => project
                .element(*id)
                .filter(|e| e.kind() == ElementKind::MisuseCase)
                .filter(|_| project.threat_scenario_idx(threat).is_some())
                .is_some_and(|e| {
                    e.links()
                        .contains(&aegis_model::LinkTarget::Threat(*threat))
                        == *linked
                }),
            Edit::SetComponentPosition {
                component,
                position,
            } => project
                .component_idx(component)
                .and_then(|i| project.component(i))
                .is_some_and(|c| c.diagram_position() == *position),
            Edit::ResetComponentPositions { components } => components.iter().all(|c| {
                project
                    .component_idx(c)
                    .and_then(|i| project.component(i))
                    .is_some_and(|comp| comp.diagram_position().is_none())
            }),
            _ => false,
        }
    }

    /// This edit with the parts of a batch that would change nothing left
    /// out (see [`unchanged`](Self::unchanged)), so its undo label counts
    /// only what changes: "change properties of 2 assets" when the third
    /// already had the property. A batch left with one edit becomes that
    /// edit, so it is named like any single change. Any other edit is
    /// returned as it is.
    #[must_use]
    pub fn changing(self, project: &Project) -> Edit {
        let Edit::Batch(items) = self else {
            return self;
        };
        let mut items: Vec<Edit> = items
            .into_iter()
            .filter(|e| !e.unchanged(project))
            .collect();
        if items.len() == 1
            && let Some(only) = items.pop()
        {
            return only;
        }
        Edit::Batch(items)
    }

    /// The undo label of a bulk edit: "remove 3 assets" (UI-04).
    #[must_use]
    pub fn bulk_label(&self) -> Option<crate::undo_label::Label> {
        use crate::undo_label::Label;
        if let Edit::RecordFindings(records) = self {
            return Some(Label::bulk("import", "test findings", records.len()));
        }
        let Edit::Batch(items) = self else {
            return None;
        };
        let (verb, noun) = match items.first()? {
            Edit::RemoveAsset { .. } => ("remove", "assets"),
            Edit::RemoveDamage { .. } => ("remove", "damage scenarios"),
            Edit::RemoveThreat { .. } => ("remove", "threat scenarios"),
            Edit::RemoveMisuseCase { .. } => ("remove", "misuse cases"),
            Edit::RemoveControl { .. } => ("remove", "security controls"),
            Edit::SetTreatment { .. } => ("set treatment of", "threat scenarios"),
            Edit::SetAssetProperty { .. } | Edit::SetAssetProperties { .. } => {
                ("change properties of", "assets")
            }
            Edit::SetImpact { .. } => ("rate", "damage scenarios"),
            Edit::SetThreatGoal { .. } => ("set goal of", "threat scenarios"),
            Edit::SetThreatClaim { .. } => ("set claim of", "threat scenarios"),
            Edit::SetThreatScaling { .. } => ("set scaling of", "threat scenarios"),
            Edit::MoveToSystem { .. } => ("move", "components"),
            _ => ("change", "items"),
        };
        Some(Label::bulk(verb, noun, items.len()))
    }

    /// The entity this edit creates, so the session can select it.
    #[must_use]
    pub fn created(&self) -> Option<crate::view::Selection> {
        use crate::view::Selection;
        match self {
            Edit::AddComponent { id, .. } | Edit::AddSystemComponent { id, .. } => {
                Some(Selection::Component(*id))
            }
            Edit::AddTrustBoundaryAround { id, .. } => Some(Selection::TrustBoundary(*id)),
            Edit::AddInterface { id, .. } => Some(Selection::Interface(*id)),
            Edit::AddDataFlow { id, .. } => Some(Selection::DataFlow(*id)),
            Edit::AddTrustBoundary { id, .. } => Some(Selection::TrustBoundary(*id)),
            Edit::AddAsset { id, .. } | Edit::AddAssetBound { id, .. } => {
                Some(Selection::Asset(*id))
            }
            Edit::AddDamage { id, .. } => Some(Selection::Damage(*id)),
            Edit::AddThreat { id, .. } | Edit::AddThreatLeading { id, .. } => {
                Some(Selection::Threat(*id))
            }
            Edit::AddMisuseCase { id, .. } => Some(Selection::MisuseCase(*id)),
            Edit::NewTree { id, .. }
            | Edit::NewFragment { id, .. }
            | Edit::MakeSharedFragment { id, .. } => Some(Selection::Tree(*id)),
            Edit::AddSharedStep { id, .. } => Some(Selection::SharedStep(*id)),
            Edit::AddTreeChild { tree, id, .. }
            | Edit::BranchStepToGate { tree, id, .. }
            | Edit::InsertParentGate { tree, id, .. }
            | Edit::AddSiblingNode { tree, id, .. } => Some(Selection::TreeNode(*tree, *id)),
            Edit::InsertLibraryItem {
                mode: crate::library::InsertMode::NewTree { id, .. },
                ..
            } => Some(Selection::Tree(*id)),
            Edit::AddControl { id, .. } | Edit::CreateBypassFromSelection { control: id, .. } => {
                Some(Selection::Control(*id))
            }
            Edit::AddGoal { id, .. } | Edit::AddGoalFor { id, .. } => Some(Selection::Goal(*id)),
            Edit::AddParty { id, .. } => Some(Selection::Party(*id)),
            Edit::AddCondition { id, .. } => Some(Selection::Condition(*id)),
            Edit::AddAssumption { id, .. } => Some(Selection::Assumption(*id)),
            Edit::AddClaim { id, .. } | Edit::AddClaimFor { id, .. } => Some(Selection::Claim(*id)),
            Edit::LinkGoalParty { goal, .. } => Some(Selection::Goal(*goal)),
            Edit::SetStepConditionLink { tree, node, .. } => {
                Some(Selection::TreeNode(*tree, *node))
            }
            Edit::LinkClaimParty { claim, .. } => Some(Selection::Claim(*claim)),
            Edit::DuplicateComponent { id, .. } => Some(Selection::Component(*id)),
            Edit::DuplicateInterface { id, .. } => Some(Selection::Interface(*id)),
            Edit::DuplicateDataFlow { id, .. } => Some(Selection::DataFlow(*id)),
            Edit::DuplicateTrustBoundary { id, .. } => Some(Selection::TrustBoundary(*id)),
            Edit::DuplicateAsset { id, .. } => Some(Selection::Asset(*id)),
            Edit::DuplicateDamage { id, .. } => Some(Selection::Damage(*id)),
            Edit::DuplicateThreat { id, .. } => Some(Selection::Threat(*id)),
            Edit::DuplicateControl { id, .. } => Some(Selection::Control(*id)),
            Edit::DuplicateGoal { id, .. } => Some(Selection::Goal(*id)),
            Edit::DuplicateClaim { id, .. } => Some(Selection::Claim(*id)),
            _ => None,
        }
    }
}

/// Everything a UI can tell the session to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Connect again (after a login, or after the server was unreachable).
    Reconnect,
    /// Reload the project list.
    Refresh,
    /// Create an empty project and open it.
    CreateProject {
        /// Display name.
        name: String,
        /// Methodology key.
        methodology_key: String,
    },
    /// Open a project (read-only until [`Command::BeginEdit`]).
    OpenProject {
        /// The project ID as listed.
        id: String,
    },
    /// Close the open project.
    CloseProject,
    /// Start a draft of a new element: the page opens, the inspector shows the
    /// draft form (UI-08). Nothing is sent to the server.
    BeginDraft(crate::view::DraftKind),
    /// Start a claim draft from an assumption, pre-linked on commit (UI-08).
    CreateClaimFromAssumption(aegis_model::AssumptionId),
    /// Create the element of the draft with this name as one edit. An empty
    /// name discards the draft and sends nothing. With `next`, a new draft
    /// starts at once. If the edit is refused, the draft stays.
    CommitDraft {
        /// The name typed in the draft.
        name: String,
        /// Start the next draft after creating this one.
        next: bool,
    },
    /// Discard the draft; nothing was sent, nothing is in the history.
    CancelDraft,
    /// Choose the asset of a threat draft.
    SetDraftAsset(aegis_model::AssetId),
    /// Choose the category of a threat draft (a position in the vocabulary).
    SetDraftCategory(usize),
    /// Choose the component of an interface draft, or the "from" end of a flow.
    SetDraftComponent(aegis_model::ComponentId),
    /// Choose the "to" end of a data flow draft.
    SetDraftTo(aegis_model::ComponentId),
    /// Choose the kind of an interface draft (a position in the vocabulary).
    SetDraftInterfaceKind(usize),
    /// Show a page of the open project.
    ShowPage(crate::view::Page),
    /// Filter the table rows of the page on screen (UI-16); an empty text
    /// clears the filter. Showing another page clears it too.
    SetFind {
        /// The text as typed.
        text: String,
        /// The text is a regular expression.
        regex: bool,
    },
    /// Select an entity (and show the page it belongs to when `navigate`).
    Select {
        /// What to select.
        selection: crate::view::Selection,
        /// Also switch to the entity's page.
        navigate: bool,
    },
    /// Show the tree of the threat at this position in the threat list.
    SelectThreat(usize),
    /// Select the node at this position in the scene, or none.
    SelectNode(Option<usize>),
    /// Show the residual (after controls) evaluation instead of the inherent one.
    ShowResidual(bool),
    /// Show these systems only; empty shows all. Sends nothing to the server.
    SetSystemView(crate::systems::SystemView),
    /// Reload the open project from the server (a read-only view whose
    /// project has a newer version).
    Reload,
    /// Take the edit lock.
    BeginEdit,
    /// Finish pending edits and give the edit lock up.
    EndEdit,
    /// Change the project.
    Edit(Edit),
    /// Undo the last edit.
    Undo,
    /// Undo the newest `n` edits as one (the history panel, UI-03).
    UndoTo(usize),
    /// Redo the last undone edit.
    Redo,
    /// Fill an empty project with a small example TARA.
    CreateSample,
    /// Rename the open project (needs the edit lock).
    RenameProject(String),
    /// Delete a project (admin).
    DeleteProject(String),
    /// Load the open project's baselines.
    LoadBaselines,
    /// Freeze the open project's saved state as a baseline.
    CreateBaseline(String),
    /// Compare the current state with a baseline (by ID), or stop comparing.
    CompareWith(Option<String>),
    /// Load the open project's recent changes.
    LoadHistory,
    /// Write a report or table of the open project to a file.
    Export {
        /// What to write.
        kind: crate::report::ExportKind,
        /// Where.
        path: std::path::PathBuf,
        /// The report profile: sections, filters, language and branding
        /// (RPT-02 to RPT-04). Boxed so the command stays small on the
        /// channel.
        profile: Box<crate::report::ReportProfile>,
    },
    /// Write review evidence for the specified confirmed project revision.
    ExportEvidence {
        kind: crate::report::ExportKind,
        path: std::path::PathBuf,
        profile: Box<crate::report::ReportProfile>,
        project_id: String,
        confirmed_seq: u64,
    },
    /// Admin: load the users.
    LoadUsers,
    /// Admin: load the server's event log (logins, exports, admin actions).
    LoadEvents,
    /// Admin: load the open sessions (password login).
    LoadSessions,
    /// Admin: create, change or delete a user.
    Admin(crate::view::AdminAction),
    /// Project access: load the open project's membership rows.
    LoadMemberships,
    /// Project access: add or change a membership row.
    SetMembership {
        /// `user:<subject>` or `group:<name>`.
        member: String,
        /// One of the six built-in role keys.
        role: String,
    },
    /// Project access: remove a membership row.
    RemoveMembership {
        /// `user:<subject>` or `group:<name>`.
        member: String,
    },
    /// Admin: break the open project's edit lock.
    BreakLock,
    /// Admin: check the open project's audit chain.
    VerifyAudit,
    /// Change the user's own password.
    ChangePassword {
        /// The current password.
        current: String,
        /// The new password.
        new: String,
    },
    /// End the session on the server; the UI then shows the login.
    LogOut,
    /// Remove a notice from the list.
    DismissNotice(u64),
    /// Fetch the signed update manifest and say whether a newer release
    /// exists (the answer is a notice).
    CheckForUpdates,
    /// Download the installer of the release the last check offered, check
    /// its size and SHA-256 against the signed manifest, and say where it is
    /// (the answer is a notice). Nothing is run.
    DownloadUpdate,
    /// Synthesizes predictive ghost attack-tree steps for the shown tree (or
    /// selected node) using the local Aegis-Core Gear 1 engine (job 089).
    SuggestTreeNodes,
    /// Reviews suggestions for an explicitly identified tree.
    ReviewTreeSuggestions {
        tree: aegis_model::TreeId,
        action: crate::suggest::TreeSuggestionAction,
    },
    /// Accepts one pending suggestion by its position in
    /// [`crate::state::ProjectView::suggestions`].
    AcceptSuggestion(usize),
    /// Accepts all remaining pending suggestions in the active branch.
    AcceptAllSuggestions,
    /// Rejects one pending suggestion by its position in
    /// [`crate::state::ProjectView::suggestions`].
    RejectSuggestion(usize),
    /// Rejects all pending suggestions in the active branch.
    RejectAllSuggestions,
    /// Loads the company catalog visible from the open project.
    LoadCompanyLibrary,
    /// Loads and validates the selected company's item pack.
    LoadCompanyLibraryItem {
        /// The item's UUID.
        item_id: String,
    },
    /// Saves a company item draft for review.
    SaveCompanyLibraryDraft {
        /// Portable item to submit.
        item: Box<aegis_model::library::LibraryItem>,
        /// Source attribution to retain in the pack.
        sources: String,
        /// Whether the author confirmed internal sharing.
        confirm_internal_sharing: bool,
    },
    /// Changes the lifecycle of a company item.
    SetCompanyLibraryState {
        /// The item's UUID.
        item_id: String,
        /// The requested lifecycle state.
        state: aegis_proto::CompanyLibraryState,
    },
    /// Copies an approved company item into the open project.
    InsertCompanyLibrary {
        /// The item's UUID.
        item_id: String,
        /// Where to insert the copy.
        mode: crate::library::InsertMode,
        /// How to copy ratings and sharing.
        options: crate::library::InsertOptions,
        /// Plain-text values for the item's slots.
        slots: std::collections::BTreeMap<String, String>,
    },
    /// Loads figure attachments of the open project (job 073).
    LoadFigures,
    /// Refreshes the open project's review record.
    LoadReviews,
    /// Appends a review action without a composer request ID.
    AddReview(crate::review::ReviewAction),
    /// Appends a review action and reports its completion to the composer.
    AppendReview {
        request_id: u64,
        action: crate::review::ReviewAction,
    },
    /// Uploads a figure attachment on the open project (job 073).
    PutFigure {
        /// Caption text.
        caption: String,
        /// Target string (`""` or `"project"` or `<kind>:<uuidv7>`).
        target: String,
        /// Raw image bytes (PNG, JPEG, or SVG).
        data: Vec<u8>,
    },
    /// Updates the caption and target of an existing figure attachment (job 073).
    UpdateFigure {
        /// Stable UUIDv7 figure identifier.
        figure_id: String,
        /// Updated caption text.
        caption: String,
        /// Updated target string.
        target: String,
    },
    /// Deletes a figure attachment from the open project (job 073).
    DeleteFigure {
        /// Stable UUIDv7 figure identifier.
        figure_id: String,
    },
    /// Runs a dry-run preview of an Excel `.xlsx` TARA import (job 080).
    PreviewExcelImport {
        /// Raw `.xlsx` workbook bytes.
        bytes: Vec<u8>,
        /// Column-to-element mapping.
        mapping: Box<crate::excel::ExcelMapping>,
    },
    /// Applies the last dry-run Excel import preview as one atomic batch with
    /// `Provenance::import` (job 080).
    ApplyExcelImport,
    /// Clears the current Excel import preview.
    ClearExcelPreview,
    /// Stop waiting to close or switch the project; pending edits stay
    /// queued and keep saving.
    CancelLeave,
    /// Roll back the edits the server has not confirmed, then close the
    /// project and release the lease.
    DiscardAndClose,
    /// Stop the session.
    Shutdown,
}
