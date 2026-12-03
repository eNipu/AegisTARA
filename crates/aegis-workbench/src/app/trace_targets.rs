//! Live owner search for Traceability editors (TRC-01, TRC-02).

use aegis_client::i18n::Catalog;
use aegis_client::traceability::trace_target_label;
use aegis_model::{ElementKind, ElementRef, Project};

const MAX_TARGET_MATCHES: usize = 40;

/// Finds up to 40 live user-visible [`ElementRef`] owners matching `query`
/// case-insensitively in stable order, excluding `exclude`.
pub(super) fn find_targets(
    project: &Project,
    catalog: &Catalog,
    query: &str,
    exclude: Option<ElementRef>,
) -> Vec<(ElementRef, String)> {
    let needle = query.trim().to_lowercase();
    let mut all = vec![
        ElementRef::Project,
        ElementRef::ItemDescription,
        ElementRef::ItemScope,
    ];
    macro_rules! add {
        ($iter:expr, $ctor:path) => {
            all.extend($iter.map(|(_, id, _)| $ctor(id)));
        };
    }
    add!(project.components(), ElementRef::Component);
    add!(project.interfaces(), ElementRef::Interface);
    add!(project.data_flows(), ElementRef::DataFlow);
    add!(project.trust_boundaries(), ElementRef::TrustBoundary);
    add!(project.assets(), ElementRef::Asset);
    add!(project.damage_scenarios(), ElementRef::Damage);
    add!(project.threat_scenarios(), ElementRef::Threat);
    add!(project.attack_trees(), ElementRef::Tree);
    add!(project.security_controls(), ElementRef::Control);
    add!(project.cybersecurity_goals(), ElementRef::Goal);
    add!(project.cybersecurity_claims(), ElementRef::Claim);
    add!(project.conditions(), ElementRef::Condition);
    add!(project.assumptions(), ElementRef::Assumption);
    add!(project.parties(), ElementRef::Party);
    add!(project.shared_steps(), ElementRef::SharedStep);
    for &kind in ElementKind::ALL {
        if kind != ElementKind::BaseLink {
            all.extend(
                project
                    .elements(kind)
                    .map(|(id, _)| ElementRef::Element(id)),
            );
        }
    }
    all.into_iter()
        .filter(|&target| exclude != Some(target))
        .filter_map(|target| {
            let label = trace_target_label(project, target, catalog)?;
            (needle.is_empty() || label.to_lowercase().contains(&needle)).then_some((target, label))
        })
        .take(MAX_TARGET_MATCHES)
        .collect()
}
