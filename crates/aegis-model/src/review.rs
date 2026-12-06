//! Stable targets for review notes and accepted changes.

use std::{fmt, str::FromStr};

use crate::{ConditionId, ElementRef, NodeId, Op, PartyId, StepTarget, TreeId};

/// A persisted target that can be tracked for changes. The review record
/// keeps the original string, including targets this version cannot parse.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReviewTarget {
    /// An element or project-level field group.
    Element(ElementRef),
    /// A responsible party.
    Party(PartyId),
    /// An applicability condition.
    Condition(ConditionId),
    /// A node within a particular tree.
    TreeNode(TreeId, NodeId),
}

impl fmt::Display for ReviewTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use ElementRef as E;
        match self {
            Self::Element(E::Project) => f.write_str("project"),
            Self::Element(E::ItemDescription) => f.write_str("item_description"),
            Self::Element(E::ItemScope) => f.write_str("item_scope"),
            Self::Element(E::Component(id)) => write!(f, "component:{id}"),
            Self::Element(E::Interface(id)) => write!(f, "interface:{id}"),
            Self::Element(E::DataFlow(id)) => write!(f, "data_flow:{id}"),
            Self::Element(E::TrustBoundary(id)) => write!(f, "trust_boundary:{id}"),
            Self::Element(E::Asset(id)) => write!(f, "asset:{id}"),
            Self::Element(E::Damage(id)) => write!(f, "damage:{id}"),
            Self::Element(E::Threat(id)) => write!(f, "threat:{id}"),
            Self::Element(E::Tree(id)) => write!(f, "tree:{id}"),
            Self::Element(E::Control(id)) => write!(f, "control:{id}"),
            Self::Element(E::Goal(id)) => write!(f, "goal:{id}"),
            Self::Element(E::Claim(id)) => write!(f, "claim:{id}"),
            Self::Element(E::Assumption(id)) => write!(f, "assumption:{id}"),
            Self::Element(E::SharedStep(id)) => write!(f, "shared_step:{id}"),
            Self::Element(E::Element(id)) => write!(f, "element:{id}"),
            Self::Party(id) | Self::Element(E::Party(id)) => write!(f, "party:{id}"),
            Self::Condition(id) | Self::Element(E::Condition(id)) => write!(f, "condition:{id}"),
            Self::TreeNode(tree, node) => write!(f, "tree_node:{tree}:{node}"),
        }
    }
}

impl FromStr for ReviewTarget {
    type Err = &'static str;

    fn from_str(target: &str) -> Result<Self, Self::Err> {
        use ElementRef as E;
        const INVALID: &str = "invalid review target";
        let target = target.trim();
        match target {
            "" | "project" => return Ok(Self::Element(E::Project)),
            "item_description" => return Ok(Self::Element(E::ItemDescription)),
            "item_scope" => return Ok(Self::Element(E::ItemScope)),
            _ => {}
        }
        let (kind, id) = target.split_once(':').ok_or(INVALID)?;
        let element = match kind {
            "component" => E::Component(id.parse().map_err(|_| INVALID)?),
            "interface" => E::Interface(id.parse().map_err(|_| INVALID)?),
            "data_flow" => E::DataFlow(id.parse().map_err(|_| INVALID)?),
            "trust_boundary" => E::TrustBoundary(id.parse().map_err(|_| INVALID)?),
            "asset" => E::Asset(id.parse().map_err(|_| INVALID)?),
            "damage" | "damage_scenario" => E::Damage(id.parse().map_err(|_| INVALID)?),
            "threat" | "threat_scenario" => E::Threat(id.parse().map_err(|_| INVALID)?),
            "tree" | "attack_tree" => E::Tree(id.parse().map_err(|_| INVALID)?),
            "control" | "security_control" => E::Control(id.parse().map_err(|_| INVALID)?),
            "goal" | "cybersecurity_goal" => E::Goal(id.parse().map_err(|_| INVALID)?),
            "claim" | "cybersecurity_claim" => E::Claim(id.parse().map_err(|_| INVALID)?),
            "assumption" => E::Assumption(id.parse().map_err(|_| INVALID)?),
            "shared_step" => E::SharedStep(id.parse().map_err(|_| INVALID)?),
            "element" => E::Element(id.parse().map_err(|_| INVALID)?),
            "party" => return Ok(Self::Party(id.parse().map_err(|_| INVALID)?)),
            "condition" => return Ok(Self::Condition(id.parse().map_err(|_| INVALID)?)),
            "tree_node" => {
                let (tree, node) = id.split_once(':').ok_or(INVALID)?;
                return Ok(Self::TreeNode(
                    tree.parse().map_err(|_| INVALID)?,
                    node.parse().map_err(|_| INVALID)?,
                ));
            }
            _ => return Err(INVALID),
        };
        Ok(Self::Element(element))
    }
}

impl Op {
    /// Visits the owners of the persisted fields changed by this operation.
    /// One exhaustive grouped match, so every variant keeps a stored owner.
    #[allow(clippy::too_many_lines)]
    pub fn visit_review_targets(&self, mut visit: impl FnMut(ReviewTarget)) {
        use ElementRef as E;

        let element = match self {
            Self::AddAsset { id, .. }
            | Self::RenameAsset { id, .. }
            | Self::SetAssetProperties { id, .. }
            | Self::RemoveAsset { id, .. } => E::Asset(*id),
            Self::SetAssetComponent { asset, .. } => E::Asset(*asset),
            Self::AddDamageScenario { id, .. }
            | Self::RenameDamageScenario { id, .. }
            | Self::SetImpact { id, .. }
            | Self::RemoveDamageScenario { id, .. } => E::Damage(*id),
            Self::SetImpactRationale { damage, .. } => E::Damage(*damage),
            Self::AddThreatScenario { id, .. }
            | Self::RenameThreatScenario { id, .. }
            | Self::SetThreatCategory { id, .. }
            | Self::RemoveThreatScenario { id, .. } => E::Threat(*id),
            Self::AddCatalogRef { threat, .. }
            | Self::RemoveCatalogRef { threat, .. }
            | Self::LinkDamage { threat, .. }
            | Self::UnlinkDamage { threat, .. }
            | Self::SetThreatFeasibility { threat, .. }
            | Self::SetThreatAttackTree { threat, .. }
            | Self::SetRiskTreatment { threat, .. }
            | Self::SetThreatGoal { threat, .. }
            | Self::LinkThreatGoal { threat, .. }
            | Self::UnlinkThreatGoal { threat, .. }
            | Self::SetThreatClaim { threat, .. }
            | Self::SetThreatScaling { threat, .. }
            | Self::SetFeasibilityRationale { threat, .. }
            | Self::SetDamageLinkRationale { threat, .. } => E::Threat(*threat),
            Self::AddSecurityControl { id, .. }
            | Self::RenameSecurityControl { id, .. }
            | Self::RemoveSecurityControl { id, .. } => E::Control(*id),
            Self::ApplyControl { control, .. }
            | Self::UnapplyControl { control, .. }
            | Self::SetControlRule { control, .. }
            | Self::SetControlKind { control, .. }
            | Self::SetControlStatus { control, .. }
            | Self::SetControlBypass { control, .. } => E::Control(*control),
            Self::AddCybersecurityGoal { id, .. }
            | Self::RenameCybersecurityGoal { id, .. }
            | Self::RemoveCybersecurityGoal { id, .. } => E::Goal(*id),
            Self::LinkGoalControl { goal, .. }
            | Self::UnlinkGoalControl { goal, .. }
            | Self::LinkGoalParty { goal, .. }
            | Self::UnlinkGoalParty { goal, .. } => E::Goal(*goal),
            Self::AddCybersecurityClaim { id, .. }
            | Self::RenameCybersecurityClaim { id, .. }
            | Self::RemoveCybersecurityClaim { id, .. } => E::Claim(*id),
            Self::LinkClaimParty { claim, .. }
            | Self::UnlinkClaimParty { claim, .. }
            | Self::LinkClaimAssumption { claim, .. }
            | Self::UnlinkClaimAssumption { claim, .. } => E::Claim(*claim),
            Self::AddAssumption { id, .. }
            | Self::RenameAssumption { id, .. }
            | Self::SetAssumptionHolds { id, .. }
            | Self::SetAssumptionExcludes { id, .. }
            | Self::RemoveAssumption { id, .. } => E::Assumption(*id),
            Self::AddSharedStep { id, .. }
            | Self::RenameSharedStep { id, .. }
            | Self::RemoveSharedStep { id, .. } => E::SharedStep(*id),
            Self::AddComponent { id, .. }
            | Self::RenameComponent { id, .. }
            | Self::SetComponentParent { id, .. }
            | Self::SetComponentSystem { id, .. }
            | Self::SetComponentPosition { id, .. }
            | Self::RemoveComponent { id, .. } => E::Component(*id),
            Self::AddInterface { id, .. }
            | Self::RenameInterface { id, .. }
            | Self::SetInterfaceKind { id, .. }
            | Self::RemoveInterface { id, .. } => E::Interface(*id),
            Self::AddDataFlow { id, .. }
            | Self::RenameDataFlow { id, .. }
            | Self::SetDataFlowInterface { id, .. }
            | Self::RemoveDataFlow { id, .. } => E::DataFlow(*id),
            Self::AddTrustBoundary { id, .. }
            | Self::RenameTrustBoundary { id, .. }
            | Self::RemoveTrustBoundary { id, .. } => E::TrustBoundary(*id),
            Self::AddBoundaryComponent { boundary, .. }
            | Self::RemoveBoundaryComponent { boundary, .. } => E::TrustBoundary(*boundary),
            Self::AddElement { id, .. }
            | Self::RenameElement { id, .. }
            | Self::RemoveElement { id, .. }
            | Self::SetElementAttribute { id, .. }
            | Self::LinkElement { id, .. }
            | Self::UnlinkElement { id, .. } => E::Element(*id),
            Self::SetProjectLanguages { .. } | Self::SetAttackFilter { .. } => E::Project,
            Self::SetDescription { target, .. }
            | Self::SetExternalRefs { target, .. }
            | Self::SetDescriptionTranslation { target, .. }
            | Self::SetTraceLink { from: target, .. }
            | Self::NeedCondition {
                element: target, ..
            }
            | Self::UnneedCondition {
                element: target, ..
            } => *target,
            Self::AddParty { id, .. }
            | Self::RenameParty { id, .. }
            | Self::SetPartyKind { id, .. }
            | Self::RemoveParty { id } => return visit(ReviewTarget::Party(*id)),
            Self::AddCondition { id, .. }
            | Self::RenameCondition { id, .. }
            | Self::SetConditionPresent { id, .. }
            | Self::RemoveCondition { id } => return visit(ReviewTarget::Condition(*id)),
            Self::AddAttackTree { id, tree, .. } => {
                for (_, node, _) in tree.iter() {
                    visit(ReviewTarget::TreeNode(*id, node));
                }
                E::Tree(*id)
            }
            Self::RemoveAttackTree { id } => E::Tree(*id),
            Self::AddTreeNode {
                tree, parent, id, ..
            }
            | Self::LinkTreeNode {
                tree,
                parent,
                child: id,
                ..
            }
            | Self::UnlinkTreeNode {
                tree,
                parent,
                child: id,
                ..
            } => {
                visit(ReviewTarget::TreeNode(*tree, *parent));
                visit(ReviewTarget::TreeNode(*tree, *id));
                E::Tree(*tree)
            }
            Self::RemoveTreeNode { tree, id: node, .. }
            | Self::RenameTreeNode { tree, id: node, .. }
            | Self::SetTreeNodeGate { tree, id: node, .. }
            | Self::SetTreeNodeKind { tree, id: node, .. }
            | Self::SetReviewMark { tree, node, .. }
            | Self::SetStepMitigation { tree, node, .. }
            | Self::UseSharedStep { tree, node, .. }
            | Self::UnuseSharedStep { tree, node, .. }
            | Self::UseFragment { tree, node, .. }
            | Self::UnuseFragment { tree, node, .. }
            | Self::NeedStepCondition { tree, node, .. }
            | Self::UnneedStepCondition { tree, node, .. } => {
                visit(ReviewTarget::TreeNode(*tree, *node));
                E::Tree(*tree)
            }
            Self::SetStepFeasibility { target, .. }
            | Self::SetStepFactor { target, .. }
            | Self::SetStepVia { target, .. }
            | Self::SetStepAttackType { target, .. }
            | Self::SetStepAttackerType { target, .. } => match target {
                StepTarget::Step(tree, node) => {
                    visit(ReviewTarget::TreeNode(*tree, *node));
                    E::Tree(*tree)
                }
                StepTarget::Shared(id) => E::SharedStep(*id),
            },
        };
        visit(match element {
            E::Condition(id) => ReviewTarget::Condition(id),
            E::Party(id) => ReviewTarget::Party(id),
            _ => ReviewTarget::Element(element),
        });
    }
}
