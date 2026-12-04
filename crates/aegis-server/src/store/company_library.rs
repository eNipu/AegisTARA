//! Records in a hosted organization's company library.

use std::collections::BTreeMap;

use aegis_model::library::company::{MAX_COMPANY_ITEM_BYTES, make_pack};
use aegis_model::library::{Facet, ItemKind, LibraryPack};
use uuid::Uuid;

use super::StoreFault;
use crate::ids::ProjectId;

/// Lifecycle state of a company item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompanyState {
    /// Awaiting approval.
    Draft,
    /// Available for reuse.
    Approved,
    /// Retired from reuse.
    Deprecated,
}

impl CompanyState {
    pub(super) const fn can_transition_to(self, next: Self) -> bool {
        matches!(
            (self, next),
            (Self::Draft, Self::Approved) | (Self::Approved, Self::Deprecated)
        )
    }

    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Approved => "approved",
            Self::Deprecated => "deprecated",
        }
    }

    pub(super) fn from_str(state: &str) -> Result<Self, StoreFault> {
        match state {
            "draft" => Ok(Self::Draft),
            "approved" => Ok(Self::Approved),
            "deprecated" => Ok(Self::Deprecated),
            _ => Err(StoreFault::Corrupt("unknown company item state".into())),
        }
    }
}

/// Listable company item metadata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompanySummary {
    /// Item identity in this catalog.
    pub id: Uuid,
    /// Project the item came from.
    pub source_project: ProjectId,
    /// Author's stable identity.
    pub author: String,
    /// Current lifecycle state.
    pub state: CompanyState,
    /// Number of recorded uses.
    pub uses: u64,
    /// Display name.
    pub name: String,
    /// Reusable item kind.
    pub kind: ItemKind,
    /// Facet values by facet.
    pub facets: BTreeMap<Facet, Vec<String>>,
}

/// Company item metadata and encoded one-item pack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompanyRecord {
    /// Listable metadata.
    pub summary: CompanySummary,
    /// Encoded company library pack.
    pub pack: Vec<u8>,
}

impl CompanyRecord {
    pub(super) fn validate_new(&self) -> Result<(), StoreFault> {
        if self.summary.state != CompanyState::Draft || self.summary.uses != 0 {
            return Err(StoreFault::Invalid(
                "company items must start as draft with zero uses".into(),
            ));
        }
        self.validate_pack().map_err(StoreFault::Invalid)
    }

    pub(super) fn validate_pack(&self) -> Result<(), String> {
        if self.pack.len() > MAX_COMPANY_ITEM_BYTES {
            return Err("company item pack exceeds 64 KiB".into());
        }
        let pack = LibraryPack::from_bytes(&self.pack).map_err(|error| error.to_string())?;
        let [item] = pack.items() else {
            return Err("a company pack must contain exactly one item".into());
        };
        let summary = &self.summary;
        let expected = make_pack(&summary.id.to_string(), item.clone(), pack.sources())
            .map_err(|error| error.to_string())?;
        if pack != expected
            || item.name != summary.name
            || item.kind != summary.kind
            || item.facets != summary.facets
        {
            return Err("company pack and summary do not match".into());
        }
        Ok(())
    }
}
