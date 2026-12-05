//! Company catalog visibility and lifecycle policy.

use aegis_model::library::company::{MAX_COMPANY_ITEM_BYTES, MAX_COMPANY_ITEMS, make_pack};
use aegis_model::library::{Facet, ItemKind, LibraryItem};
use tonic::{Request, Status};
use uuid::Uuid;

use super::{AegisService, project_id};
use crate::access::Permission;
use crate::auth::Principal;
use crate::error::ServerError;
use crate::ids::ProjectId;
use crate::pb;
use crate::store::company_library::{CompanyRecord, CompanyState, CompanySummary};
use crate::store::{ProjectStore, StoreFault};

// Match the pack model's sources limit, bounding bytes before counting characters.
const MAX_ATTRIBUTION_CHARS: usize = 2_000;
const MAX_ATTRIBUTION_BYTES: usize = MAX_ATTRIBUTION_CHARS * 4;

impl<S: ProjectStore> AegisService<S> {
    async fn company_project<T: Sync>(
        &self,
        request: &Request<T>,
        id: &str,
        permission: Permission,
    ) -> Result<(ProjectId, Principal), Status> {
        Principal::of(request)?;
        let id = project_id(id)?;
        let who = self.require_access(request, id, permission)?;
        self.registry.with(id, |_| async { Ok(()) }).await?;
        Ok((id, who))
    }

    fn company_owner(&self, item: &CompanySummary, who: &Principal) -> bool {
        self.access
            .has_role(item.source_project, who, "methodology_owner")
    }

    fn company_visible(&self, item: &CompanySummary, who: &Principal) -> bool {
        item.state != CompanyState::Draft
            || self.company_owner(item, who)
            || (item.author == who.qualified_member_key()
                && self.access_allows(item.source_project, who, Permission::Read))
    }

    fn company_summary(&self, item: &CompanySummary, who: &Principal) -> pb::CompanyLibrarySummary {
        pb::CompanyLibrarySummary {
            item_id: item.id.to_string(),
            name: item.name.clone(),
            kind: match item.kind {
                ItemKind::Leaf => "leaf",
                ItemKind::Fragment => "fragment",
                ItemKind::Tree => "tree",
                ItemKind::Template => "template",
                ItemKind::System => "system",
            }
            .into(),
            facets: item
                .facets
                .iter()
                .flat_map(|(facet, values)| {
                    let key = match facet {
                        Facet::Stride => "stride",
                        Facet::Interface => "interface",
                        Facet::Asset => "asset",
                        Facet::Attack => "attack",
                        Facet::Catalog => "catalog",
                    };
                    values.iter().map(move |value| pb::CompanyLibraryFacet {
                        facet: key.into(),
                        value: value.clone(),
                    })
                })
                .collect(),
            state: match item.state {
                CompanyState::Draft => pb::CompanyLibraryState::Draft,
                CompanyState::Approved => pb::CompanyLibraryState::Approved,
                CompanyState::Deprecated => pb::CompanyLibraryState::Deprecated,
            }
            .into(),
            uses: item.uses,
            can_transition: item.state != CompanyState::Deprecated && self.company_owner(item, who),
        }
    }

    async fn visible_company_record(
        &self,
        id: &str,
        who: &Principal,
    ) -> Result<CompanyRecord, Status> {
        let id = Uuid::parse_str(id).map_err(|_| ServerError::InvalidRequest("item_id"))?;
        self.registry
            .store()
            .get_company_item(id)
            .await
            .map_err(ServerError::from)?
            .filter(|record| self.company_visible(&record.summary, who))
            .ok_or_else(|| Status::not_found("company library item not found"))
    }

    pub(super) async fn company_list(
        &self,
        request: &Request<pb::ListCompanyLibraryRequest>,
    ) -> Result<pb::ListCompanyLibraryResponse, Status> {
        let (_, who) = self
            .company_project(request, &request.get_ref().project_id, Permission::Read)
            .await?;
        let items = self
            .registry
            .store()
            .list_company_items()
            .await
            .map_err(ServerError::from)?;
        Ok(pb::ListCompanyLibraryResponse {
            items: items
                .iter()
                .filter(|item| self.company_visible(item, &who))
                .take(MAX_COMPANY_ITEMS)
                .map(|item| self.company_summary(item, &who))
                .collect(),
        })
    }

    pub(super) async fn company_get(
        &self,
        request: &Request<pb::GetCompanyLibraryItemRequest>,
    ) -> Result<pb::GetCompanyLibraryItemResponse, Status> {
        let req = request.get_ref();
        let (_, who) = self
            .company_project(request, &req.project_id, Permission::Read)
            .await?;
        let record = self.visible_company_record(&req.item_id, &who).await?;
        Ok(pb::GetCompanyLibraryItemResponse {
            item: Some(self.company_summary(&record.summary, &who)),
            pack: record.pack.into(),
        })
    }

    pub(super) async fn company_create(
        &self,
        request: &Request<pb::CreateCompanyLibraryDraftRequest>,
    ) -> Result<pb::CompanyLibrarySummary, Status> {
        let req = request.get_ref();
        let (source_project, who) = self
            .company_project(request, &req.project_id, Permission::Write)
            .await?;
        self.require_compatible_write(request)?;
        if !req.confirm_internal_sharing {
            return Err(ServerError::InvalidRequest("confirm_internal_sharing").into());
        }
        if req.item_json.len() > MAX_COMPANY_ITEM_BYTES {
            return Err(ServerError::InvalidRequest("item_json exceeds 64 KiB").into());
        }
        if req.attribution.len() > MAX_ATTRIBUTION_BYTES
            || req.attribution.chars().count() > MAX_ATTRIBUTION_CHARS
        {
            return Err(ServerError::InvalidRequest("attribution is too long").into());
        }
        let item: LibraryItem = serde_json::from_slice(&req.item_json)
            .map_err(|_| ServerError::InvalidRequest("malformed company item JSON"))?;
        let id = Uuid::new_v4();
        let pack = make_pack(&id.to_string(), item, &req.attribution).map_err(|_| {
            ServerError::InvalidRequest("invalid company library item or attribution")
        })?;
        let [item] = pack.items() else {
            return Err(ServerError::Internal.into());
        };
        let record = CompanyRecord {
            summary: CompanySummary {
                id,
                source_project,
                author: who.qualified_member_key(),
                state: CompanyState::Draft,
                uses: 0,
                name: item.name.clone(),
                kind: item.kind,
                facets: item.facets.clone(),
            },
            pack: pack.to_bytes(),
        };
        self.registry
            .store()
            .create_company_item(&record)
            .await
            .map_err(|fault| match fault {
                StoreFault::QuotaExceeded(_) => {
                    Status::resource_exhausted("company library is full")
                }
                other => ServerError::from(other).into(),
            })?;
        Ok(self.company_summary(&record.summary, &who))
    }

    pub(super) async fn company_set_state(
        &self,
        request: &Request<pb::SetCompanyLibraryStateRequest>,
    ) -> Result<pb::CompanyLibrarySummary, Status> {
        let req = request.get_ref();
        let (_, who) = self
            .company_project(request, &req.project_id, Permission::Read)
            .await?;
        self.require_compatible_write(request)?;
        let next = match pb::CompanyLibraryState::try_from(req.state) {
            Ok(pb::CompanyLibraryState::Approved) => CompanyState::Approved,
            Ok(pb::CompanyLibraryState::Deprecated) => CompanyState::Deprecated,
            _ => return Err(ServerError::InvalidRequest("target company library state").into()),
        };
        let mut item = self
            .visible_company_record(&req.item_id, &who)
            .await?
            .summary;
        if !self.company_owner(&item, &who) {
            return Err(ServerError::NotAuthorized.into());
        }
        if !self
            .registry
            .store()
            .transition_company_item(item.id, item.state, next)
            .await
            .map_err(ServerError::from)?
        {
            return Err(Status::failed_precondition(
                "company library state cannot transition to target",
            ));
        }
        item.state = next;
        Ok(self.company_summary(&item, &who))
    }
}
