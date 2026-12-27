//! The gRPC calls the client makes, with typed results.
//!
//! [`Connection`] is a thin, cloneable wrapper over the generated client. It
//! adds what every call needs: signing (the credential provider), error
//! mapping to [`ClientError`], and the size caps of rule R3 on what comes
//! back (a snapshot is at most `MAX_PROJECT_FILE_BYTES`). It speaks gRPC or
//! gRPC-Web ([`Transport`]).
//!
//! [`Public`] calls the unauthenticated `Accounts` service: how to log in,
//! and the password login itself.

use std::sync::Arc;
use std::time::Duration;

use aegis_auth::layer::{CredentialProvider, SignRequests, Signed};
use aegis_model::{MAX_PROJECT_FILE_BYTES, Methodology};
use aegis_proto::accounts_client::AccountsClient;
use aegis_proto::aegis_client::AegisClient;
use aegis_proto::{self as pb};
use bytes::Bytes;
use tower::Layer;

use crate::error::ClientError;
use crate::origin::{Origin, OriginError};
use crate::phrase::Explain as _;
use crate::transport::{Transport, TransportKind};

/// Largest answer the client reads (R3): a full project snapshot chunk or
/// list, with room to spare.
const MAX_ANSWER_BYTES: usize = 32 * 1024 * 1024;

/// What the server said about itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerInfo {
    /// Server version.
    pub server_version: String,
    /// The engine version compiled into the server.
    pub engine_version: String,
    /// Calculation semantics version (`0` for legacy servers).
    pub engine_semantics_version: u32,
    /// Current protocol version spoken by the server (`0` for legacy servers).
    pub protocol_version: u32,
    /// Oldest protocol version accepted for writes (`0` for legacy servers).
    pub min_protocol_version: u32,
    /// Hosted methodologies.
    pub methodologies: Vec<pb::MethodologyInfo>,
    /// Lease length.
    pub lease: Duration,
    /// The server's license summary, if it has one.
    pub license: Option<pb::LicenseInfo>,
    /// An administrator has switched the AI features on.
    pub ai_enabled: bool,
}

impl ServerInfo {
    /// Returns the server's advertised compatibility contract (ADR 0075).
    #[must_use]
    pub fn engine_contract(&self) -> aegis_model::EngineContract {
        aegis_model::EngineContract {
            engine_version: self.engine_version.clone(),
            engine_semantics: self.engine_semantics_version,
            protocol_version: self.protocol_version,
            min_protocol_version: self.min_protocol_version,
        }
    }
}

/// A project as downloaded.
#[derive(Debug)]
pub struct Downloaded {
    /// Facts about the project.
    pub summary: pb::ProjectSummary,
    /// The sequence number the snapshot is current as of.
    pub last_seq: u64,
    /// Who holds the lease now, if anyone.
    pub lock_holder: String,
    /// `Project::save` bytes.
    pub snapshot: Vec<u8>,
}

/// A connection to one server, signing every request.
pub struct Connection<P> {
    client: AegisClient<Signed<P, Transport>>,
    contract: aegis_model::ClientContract,
}

impl<P> Clone for Connection<P> {
    fn clone(&self) -> Self {
        Connection {
            client: self.client.clone(),
            contract: self.contract.clone(),
        }
    }
}

impl<P: CredentialProvider> Connection<P> {
    /// Connects to `url` (for example `https://aegis.example.com`) with the
    /// default transport for it ([`TransportKind::auto`]). `url` is also what
    /// DPoP proofs are bound to, so it must be the address the server was
    /// configured with as its public URL.
    ///
    /// # Errors
    ///
    /// [`ClientError::Transport`] if the address is bad or unreachable.
    pub async fn connect(url: &str, provider: Arc<P>) -> Result<Self, ClientError> {
        Self::connect_with(url, TransportKind::auto(url), provider).await
    }

    /// Like [`connect`](Self::connect), with a chosen transport.
    ///
    /// # Errors
    ///
    /// [`ClientError::Transport`] if the address is bad or unreachable.
    pub async fn connect_with(
        url: &str,
        kind: TransportKind,
        provider: Arc<P>,
    ) -> Result<Self, ClientError> {
        let transport = Transport::connect(url, kind).await?;
        let signed = SignRequests::new(provider, url).layer(transport);
        Ok(Connection {
            client: AegisClient::new(signed).max_decoding_message_size(MAX_ANSWER_BYTES),
            contract: aegis_model::ClientContract::current(),
        })
    }

    /// Overrides the compatibility identity sent on write requests (ADR 0075).
    /// Setting both `engine_semantics` and `protocol_version` to `0` omits the
    /// headers to simulate a legacy pre-224 client.
    #[must_use]
    pub fn with_client_contract(mut self, contract: aegis_model::ClientContract) -> Self {
        self.contract = contract;
        self
    }

    fn write_request<T>(&self, message: T) -> tonic::Request<T> {
        let mut req = tonic::Request::new(message);
        if self.contract.engine_semantics > 0
            && let Ok(val) = self.contract.engine_semantics.to_string().parse()
        {
            req.metadata_mut()
                .insert(aegis_proto::ENGINE_SEMANTICS_HEADER, val);
        }
        if self.contract.protocol_version > 0
            && let Ok(val) = self.contract.protocol_version.to_string().parse()
        {
            req.metadata_mut()
                .insert(aegis_proto::PROTOCOL_VERSION_HEADER, val);
        }
        req
    }

    /// Asks who the server is.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn info(&self) -> Result<ServerInfo, ClientError> {
        let r = self
            .client
            .clone()
            .get_server_info(pb::GetServerInfoRequest {})
            .await?
            .into_inner();
        Ok(ServerInfo {
            server_version: r.server_version,
            engine_version: r.engine_version,
            engine_semantics_version: r.engine_semantics_version,
            protocol_version: r.protocol_version,
            min_protocol_version: r.min_protocol_version,
            methodologies: r.methodologies,
            lease: Duration::from_millis(r.lease_ms),
            license: r.license,
            ai_enabled: r.ai_enabled,
        })
    }

    /// The methodology the server hosts under `key`, read from its pack.
    ///
    /// # Errors
    ///
    /// [`ClientError::Protocol`] if the pack is invalid.
    pub async fn methodology(&self, key: &str) -> Result<Arc<Methodology>, ClientError> {
        let r = self
            .client
            .clone()
            .get_methodology(pb::GetMethodologyRequest {
                key: key.to_owned(),
            })
            .await?
            .into_inner();
        Methodology::read_pack(r.pack.as_ref())
            .map(Arc::new)
            .map_err(|e| ClientError::Protocol(e.phrase()))
    }

    /// Lists projects.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn list_projects(&self) -> Result<Vec<pb::ProjectSummary>, ClientError> {
        Ok(self
            .client
            .clone()
            .list_projects(pb::ListProjectsRequest {})
            .await?
            .into_inner()
            .projects)
    }

    /// Creates an empty project.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn create_project(
        &self,
        name: &str,
        methodology_key: &str,
    ) -> Result<pb::ProjectSummary, ClientError> {
        self.client
            .clone()
            .create_project(self.write_request(pb::CreateProjectRequest {
                name: name.to_owned(),
                methodology_key: methodology_key.to_owned(),
            }))
            .await?
            .into_inner()
            .project
            .ok_or_else(|| ClientError::Protocol("no project in the answer".into()))
    }

    /// Downloads a project snapshot, reassembling the chunks. Stops at
    /// [`MAX_PROJECT_FILE_BYTES`] (R3).
    ///
    /// # Errors
    ///
    /// [`ClientError::Protocol`] for a stream that breaks the contract.
    pub async fn open_project(&self, id: &str) -> Result<Downloaded, ClientError> {
        let stream = self
            .client
            .clone()
            .open_project(pb::OpenProjectRequest {
                project_id: id.to_owned(),
            })
            .await?
            .into_inner();
        let (header, snapshot) = read_snapshot(stream).await?;
        Ok(Downloaded {
            summary: header
                .project
                .ok_or_else(|| ClientError::Protocol("no project in the header".into()))?,
            last_seq: header.last_seq,
            lock_holder: header.lock_holder,
            snapshot,
        })
    }

    /// Downloads a baseline's snapshot. Returns its sequence number and the
    /// `Project::save` bytes. Stops at [`MAX_PROJECT_FILE_BYTES`] (R3).
    ///
    /// # Errors
    ///
    /// [`ClientError::Protocol`] for a stream that breaks the contract.
    pub async fn baseline(
        &self,
        project: &str,
        baseline: &str,
    ) -> Result<(u64, Vec<u8>), ClientError> {
        let stream = self
            .client
            .clone()
            .get_baseline(pb::GetBaselineRequest {
                project_id: project.to_owned(),
                baseline_id: baseline.to_owned(),
            })
            .await?
            .into_inner();
        let (header, snapshot) = read_snapshot(stream).await?;
        Ok((header.last_seq, snapshot))
    }

    /// Lists a project's baselines, oldest first.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn baselines(&self, project: &str) -> Result<Vec<pb::BaselineInfo>, ClientError> {
        Ok(self
            .client
            .clone()
            .list_baselines(pb::ListBaselinesRequest {
                project_id: project.to_owned(),
            })
            .await?
            .into_inner()
            .baselines)
    }

    /// Freezes the project's current server state as a baseline.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn create_baseline(
        &self,
        project: &str,
        name: &str,
    ) -> Result<pb::BaselineInfo, ClientError> {
        Ok(self
            .client
            .clone()
            .create_baseline(self.write_request(pb::CreateBaselineRequest {
                project_id: project.to_owned(),
                name: name.to_owned(),
            }))
            .await?
            .into_inner())
    }

    /// Renames a project (needs the lease).
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn rename_project(
        &self,
        project: &str,
        token: &str,
        name: &str,
    ) -> Result<pb::ProjectSummary, ClientError> {
        Ok(self
            .client
            .clone()
            .rename_project(self.write_request(pb::RenameProjectRequest {
                project_id: project.to_owned(),
                lock_token: token.to_owned(),
                name: name.to_owned(),
            }))
            .await?
            .into_inner())
    }

    /// Deletes a project (admin).
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn delete_project(&self, project: &str) -> Result<(), ClientError> {
        self.client
            .clone()
            .delete_project(self.write_request(pb::DeleteProjectRequest {
                project_id: project.to_owned(),
            }))
            .await?;
        Ok(())
    }

    /// The latest accepted changes of a project, newest first.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn history(
        &self,
        project: &str,
        limit: u32,
    ) -> Result<Vec<pb::HistoryEntry>, ClientError> {
        Ok(self
            .client
            .clone()
            .list_history(pb::ListHistoryRequest {
                project_id: project.to_owned(),
                limit,
            })
            .await?
            .into_inner()
            .entries)
    }

    /// Records an export in the server's event log, with an optional
    /// machine-readable profile summary (RPT-03).
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn record_export(
        &self,
        project: &str,
        kind: &str,
        detail: &str,
    ) -> Result<(), ClientError> {
        self.client
            .clone()
            .record_export(pb::RecordExportRequest {
                project_id: project.to_owned(),
                kind: kind.to_owned(),
                detail: detail.to_owned(),
            })
            .await?;
        Ok(())
    }

    /// Adds to a project's review record (REV-01): a note, or the resolving
    /// or reopening of a thread. Needs no edit lease.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn add_review_entry(
        &self,
        request: pb::AddReviewEntryRequest,
    ) -> Result<pb::ReviewEntry, ClientError> {
        Ok(self
            .client
            .clone()
            .add_review_entry(self.write_request(request))
            .await?
            .into_inner())
    }

    /// A project's review record, and whether its hash chain is intact.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn review_entries(
        &self,
        project: &str,
    ) -> Result<pb::ListReviewEntriesResponse, ClientError> {
        self.list_review_entries(project, false).await
    }

    /// Lists the review record with accepted target change positions when available.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn review_entries_with_changes(
        &self,
        project: &str,
    ) -> Result<pb::ListReviewEntriesResponse, ClientError> {
        self.list_review_entries(project, true).await
    }

    async fn list_review_entries(
        &self,
        project: &str,
        include_change_status: bool,
    ) -> Result<pb::ListReviewEntriesResponse, ClientError> {
        Ok(self
            .client
            .clone()
            .list_review_entries(pb::ListReviewEntriesRequest {
                project_id: project.to_owned(),
                include_change_status,
            })
            .await?
            .into_inner())
    }

    /// The company library rows the caller may see for `project` (job 087).
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn list_company_library(
        &self,
        project: &str,
    ) -> Result<pb::ListCompanyLibraryResponse, ClientError> {
        Ok(self
            .client
            .clone()
            .list_company_library(pb::ListCompanyLibraryRequest {
                project_id: project.to_owned(),
            })
            .await?
            .into_inner())
    }

    /// One company library item with its encoded pack.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn get_company_library_item(
        &self,
        project: &str,
        item_id: &str,
    ) -> Result<pb::GetCompanyLibraryItemResponse, ClientError> {
        Ok(self
            .client
            .clone()
            .get_company_library_item(pb::GetCompanyLibraryItemRequest {
                project_id: project.to_owned(),
                item_id: item_id.to_owned(),
            })
            .await?
            .into_inner())
    }

    /// Saves a company library draft.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn create_company_library_draft(
        &self,
        request: pb::CreateCompanyLibraryDraftRequest,
    ) -> Result<pb::CompanyLibrarySummary, ClientError> {
        Ok(self
            .client
            .clone()
            .create_company_library_draft(self.write_request(request))
            .await?
            .into_inner())
    }

    /// Approves or deprecates a company library item.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn set_company_library_state(
        &self,
        request: pb::SetCompanyLibraryStateRequest,
    ) -> Result<pb::CompanyLibrarySummary, ClientError> {
        Ok(self
            .client
            .clone()
            .set_company_library_state(self.write_request(request))
            .await?
            .into_inner())
    }

    /// Breaks another user's edit lease (admin).
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn break_lock(&self, project: &str) -> Result<(), ClientError> {
        self.client
            .clone()
            .break_lock(pb::LockRequest {
                project_id: project.to_owned(),
            })
            .await?;
        Ok(())
    }

    /// Checks a project's audit hash chain (admin).
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn verify_audit(
        &self,
        project: &str,
    ) -> Result<pb::VerifyAuditResponse, ClientError> {
        Ok(self
            .client
            .clone()
            .verify_audit(pb::VerifyAuditRequest {
                project_id: project.to_owned(),
            })
            .await?
            .into_inner())
    }

    /// Who the server thinks this user is.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn who_am_i(&self) -> Result<pb::WhoAmIResponse, ClientError> {
        Ok(self
            .client
            .clone()
            .who_am_i(pb::WhoAmIRequest {})
            .await?
            .into_inner())
    }

    /// Ends the password session on the server.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn log_out(&self) -> Result<(), ClientError> {
        self.client.clone().log_out(pb::LogOutRequest {}).await?;
        Ok(())
    }

    /// Changes the user's own password.
    ///
    /// # Errors
    ///
    /// [`ServerCode::InvalidCredentials`](crate::error::ServerCode::InvalidCredentials)
    /// for a wrong current password, [`ServerCode::WeakPassword`](crate::error::ServerCode::WeakPassword).
    pub async fn change_password(&self, current: &str, new: &str) -> Result<(), ClientError> {
        self.client
            .clone()
            .change_password(pb::ChangePasswordRequest {
                current_password: current.to_owned(),
                new_password: new.to_owned(),
            })
            .await?;
        Ok(())
    }

    /// Every user (admin).
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn users(&self) -> Result<Vec<pb::UserInfo>, ClientError> {
        Ok(self
            .client
            .clone()
            .list_users(pb::ListUsersRequest {})
            .await?
            .into_inner()
            .users)
    }

    /// Creates a user (admin).
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn create_user(
        &self,
        request: pb::CreateUserRequest,
    ) -> Result<pb::UserInfo, ClientError> {
        Ok(self.client.clone().create_user(request).await?.into_inner())
    }

    /// Changes a user (admin).
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn update_user(
        &self,
        request: pb::UpdateUserRequest,
    ) -> Result<pb::UserInfo, ClientError> {
        Ok(self.client.clone().update_user(request).await?.into_inner())
    }

    /// The newest events of the server's event log, newest first (admin).
    ///
    /// # Errors
    ///
    /// [`ServerCode::NotAdmin`](crate::error::ServerCode::NotAdmin), or any
    /// other [`ClientError`]; a server with no event log answers
    /// `ServerCode::Other("no_event_log")`.
    pub async fn events(&self, limit: u32) -> Result<Vec<pb::EventInfo>, ClientError> {
        Ok(self
            .client
            .clone()
            .list_events(pb::ListEventsRequest { limit })
            .await?
            .into_inner()
            .events)
    }

    /// The open sessions (admin, password login).
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn sessions(&self) -> Result<Vec<pb::SessionInfo>, ClientError> {
        Ok(self
            .client
            .clone()
            .list_sessions(pb::ListSessionsRequest {})
            .await?
            .into_inner()
            .sessions)
    }

    /// Ends one session by its ID (admin).
    ///
    /// # Errors
    ///
    /// Any [`ClientError`]; `unknown_session` if it ended already.
    pub async fn revoke_session(&self, id: &str) -> Result<(), ClientError> {
        self.client
            .clone()
            .revoke_session(pb::RevokeSessionRequest { id: id.to_owned() })
            .await?;
        Ok(())
    }

    /// The login switch.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn server_settings(&self) -> Result<pb::ServerSettings, ClientError> {
        Ok(self
            .client
            .clone()
            .get_server_settings(pb::GetServerSettingsRequest {})
            .await?
            .into_inner())
    }

    /// Turns password login on or off (admin).
    ///
    /// # Errors
    ///
    /// [`ServerCode::NoCompanyLogin`](crate::error::ServerCode::NoCompanyLogin)
    /// when `enabled` is false and the server has no company login, or any
    /// other [`ClientError`].
    pub async fn set_password_login(
        &self,
        enabled: bool,
    ) -> Result<pb::ServerSettings, ClientError> {
        Ok(self
            .client
            .clone()
            .set_password_login(pb::SetPasswordLoginRequest { enabled })
            .await?
            .into_inner())
    }

    /// Deletes a user (admin).
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn delete_user(&self, username: &str) -> Result<(), ClientError> {
        self.client
            .clone()
            .delete_user(pb::DeleteUserRequest {
                username: username.to_owned(),
            })
            .await?;
        Ok(())
    }

    /// The membership rows of a project (requires `read` on the project; job
    /// 058, ACC-01).
    ///
    /// # Errors
    ///
    /// Any [`ClientError`]; [`ServerCode::NotAuthorized`](crate::error::ServerCode::NotAuthorized)
    /// when the caller may not read the project.
    pub async fn memberships(
        &self,
        project_id: &str,
    ) -> Result<Vec<pb::MembershipInfo>, ClientError> {
        Ok(self
            .client
            .clone()
            .list_memberships(pb::ListMembershipsRequest {
                project_id: project_id.to_owned(),
            })
            .await?
            .into_inner()
            .memberships)
    }

    /// Adds or changes a membership row (requires `manage` on the project).
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn set_membership(
        &self,
        project_id: &str,
        member: &str,
        role: &str,
    ) -> Result<pb::MembershipInfo, ClientError> {
        Ok(self
            .client
            .clone()
            .set_membership(pb::SetMembershipRequest {
                project_id: project_id.to_owned(),
                member: member.to_owned(),
                role: role.to_owned(),
            })
            .await?
            .into_inner())
    }

    /// Removes a membership row (requires `manage` on the project). The last
    /// owner row is refused by the server.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn remove_membership(
        &self,
        project_id: &str,
        member: &str,
    ) -> Result<(), ClientError> {
        self.client
            .clone()
            .remove_membership(pb::RemoveMembershipRequest {
                project_id: project_id.to_owned(),
                member: member.to_owned(),
            })
            .await?;
        Ok(())
    }

    /// Uploads a PNG, JPEG, or sanitized static SVG figure to a project
    /// (requires the edit lease; job 073, ARC-01, RPT-06).
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn put_figure(
        &self,
        project: &str,
        token: &str,
        caption: &str,
        target: &str,
        data: Vec<u8>,
    ) -> Result<pb::FigureInfo, ClientError> {
        let media_type = sniff_media_type(&data).to_owned();
        let chunks: Vec<Bytes> = data.chunks(64 * 1024).map(Bytes::copy_from_slice).collect();
        Ok(self
            .client
            .clone()
            .put_figure(self.write_request(pb::PutFigureRequest {
                project_id: project.to_owned(),
                lock_token: token.to_owned(),
                caption: caption.to_owned(),
                target: target.to_owned(),
                media_type,
                chunks,
            }))
            .await?
            .into_inner())
    }

    /// Lists metadata for all figures attached to a project.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn list_figures(&self, project: &str) -> Result<Vec<pb::FigureInfo>, ClientError> {
        Ok(self
            .client
            .clone()
            .list_figures(pb::ListFiguresRequest {
                project_id: project.to_owned(),
            })
            .await?
            .into_inner()
            .figures)
    }

    /// Downloads a figure's metadata and raw bytes by streaming chunks. Stops
    /// at 5 MiB (`MAX_FIGURE_BYTES`, R3).
    ///
    /// # Errors
    ///
    /// [`ClientError::Protocol`] if the stream breaks the contract or exceeds
    /// 5 MiB.
    pub async fn get_figure(
        &self,
        project: &str,
        figure_id: &str,
    ) -> Result<(pb::FigureInfo, Vec<u8>), ClientError> {
        const MAX_FIGURE_BYTES: u64 = 5 * 1024 * 1024;
        let mut stream = self
            .client
            .clone()
            .get_figure(pb::GetFigureRequest {
                project_id: project.to_owned(),
                figure_id: figure_id.to_owned(),
            })
            .await?
            .into_inner();
        let mut info: Option<pb::FigureInfo> = None;
        let mut data = Vec::new();
        while let Some(chunk) = stream.message().await? {
            if let Some(i) = chunk.info {
                if info.is_some() {
                    return Err(ClientError::Protocol("second figure header".into()));
                }
                let promised = usize::try_from(i.byte_len.min(MAX_FIGURE_BYTES)).unwrap_or(0);
                data.reserve(promised);
                info = Some(i);
            } else if info.is_none() {
                return Err(ClientError::Protocol("figure data before header".into()));
            }
            if (data.len() + chunk.data.len()) as u64 > MAX_FIGURE_BYTES {
                return Err(ClientError::Protocol(
                    "figure is larger than the allowed maximum".into(),
                ));
            }
            data.extend_from_slice(&chunk.data);
        }
        let info = info.ok_or_else(|| ClientError::Protocol("empty figure stream".into()))?;
        if data.len() as u64 != info.byte_len {
            return Err(ClientError::Protocol(
                "figure stream is shorter than announced".into(),
            ));
        }
        Ok((info, data))
    }

    /// Updates a figure's caption and/or target (requires the edit lease).
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn update_figure(
        &self,
        project: &str,
        token: &str,
        figure_id: &str,
        caption: &str,
        target: &str,
    ) -> Result<pb::FigureInfo, ClientError> {
        Ok(self
            .client
            .clone()
            .update_figure(self.write_request(pb::UpdateFigureRequest {
                project_id: project.to_owned(),
                lock_token: token.to_owned(),
                figure_id: figure_id.to_owned(),
                caption: caption.to_owned(),
                target: target.to_owned(),
            }))
            .await?
            .into_inner())
    }

    /// Deletes a figure from a project (requires the edit lease).
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn delete_figure(
        &self,
        project: &str,
        token: &str,
        figure_id: &str,
    ) -> Result<(), ClientError> {
        self.client
            .clone()
            .delete_figure(self.write_request(pb::DeleteFigureRequest {
                project_id: project.to_owned(),
                lock_token: token.to_owned(),
                figure_id: figure_id.to_owned(),
            }))
            .await?;
        Ok(())
    }
}

/// Reassembles a chunked snapshot stream: the header, then the bytes.
/// Stops at [`MAX_PROJECT_FILE_BYTES`] (R3).
async fn read_snapshot(
    mut stream: tonic::Streaming<pb::OpenProjectChunk>,
) -> Result<(pb::OpenProjectHeader, Vec<u8>), ClientError> {
    {
        let mut header: Option<pb::OpenProjectHeader> = None;
        let mut snapshot = Vec::new();
        while let Some(chunk) = stream.message().await? {
            if let Some(h) = chunk.header {
                if header.is_some() {
                    return Err(ClientError::Protocol("second header".into()));
                }
                // Reserve what the server promised, within the cap.
                let promised =
                    usize::try_from(h.snapshot_bytes.min(MAX_PROJECT_FILE_BYTES)).unwrap_or(0);
                snapshot.reserve(promised);
                header = Some(h);
            } else if header.is_none() {
                return Err(ClientError::Protocol("data before the header".into()));
            }
            if (snapshot.len() + chunk.data.len()) as u64 > MAX_PROJECT_FILE_BYTES {
                return Err(ClientError::Protocol(
                    "snapshot is larger than the allowed maximum".into(),
                ));
            }
            snapshot.extend_from_slice(&chunk.data);
        }
        let header = header.ok_or_else(|| ClientError::Protocol("empty stream".into()))?;
        if snapshot.len() as u64 != header.snapshot_bytes {
            return Err(ClientError::Protocol(
                "snapshot is shorter than announced".into(),
            ));
        }
        Ok((header, snapshot))
    }
}

fn sniff_media_type(data: &[u8]) -> &'static str {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if data.starts_with(b"\xff\xd8") {
        "image/jpeg"
    } else {
        "image/svg+xml"
    }
}

impl<P: CredentialProvider> Connection<P> {
    /// Takes the edit lease.
    ///
    /// # Errors
    ///
    /// [`ServerCode::LockHeld`](crate::error::ServerCode::LockHeld) if someone else has it.
    pub async fn acquire(&self, project: &str) -> Result<pb::Lease, ClientError> {
        Ok(self
            .client
            .clone()
            .acquire_lock(self.write_request(pb::LockRequest {
                project_id: project.to_owned(),
            }))
            .await?
            .into_inner())
    }

    /// Renews the lease.
    ///
    /// # Errors
    ///
    /// [`ServerCode::LockInvalid`](crate::error::ServerCode::LockInvalid) if it is gone.
    pub async fn renew(&self, project: &str, token: &str) -> Result<pb::Lease, ClientError> {
        Ok(self
            .client
            .clone()
            .renew_lock(self.write_request(pb::RenewLockRequest {
                project_id: project.to_owned(),
                token: token.to_owned(),
            }))
            .await?
            .into_inner())
    }

    /// Gives the lease up.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`]; callers usually ignore a failure here, because
    /// the lease expires on its own.
    pub async fn release(&self, project: &str, token: &str) -> Result<(), ClientError> {
        self.client
            .clone()
            .release_lock(pb::ReleaseLockRequest {
                project_id: project.to_owned(),
                token: token.to_owned(),
            })
            .await?;
        Ok(())
    }

    /// Submits a batch of encoded ops.
    ///
    /// # Errors
    ///
    /// The server's refusal, with its code.
    pub async fn submit(
        &self,
        project: &str,
        token: &str,
        base_seq: u64,
        ops: Vec<Bytes>,
    ) -> Result<u64, ClientError> {
        self.submit_with_library_uses(project, token, base_seq, ops, Vec::new())
            .await
    }

    /// Submits a batch of encoded ops with attributed company library item IDs.
    ///
    /// # Errors
    ///
    /// The server's refusal, with its code.
    pub async fn submit_with_library_uses(
        &self,
        project: &str,
        token: &str,
        base_seq: u64,
        ops: Vec<Bytes>,
        company_library_item_ids: Vec<String>,
    ) -> Result<u64, ClientError> {
        Ok(self
            .client
            .clone()
            .submit_ops(self.write_request(pb::SubmitOpsRequest {
                project_id: project.to_owned(),
                lock_token: token.to_owned(),
                base_seq,
                ops,
                company_library_item_ids,
            }))
            .await?
            .into_inner()
            .last_seq)
    }

    /// The project's newest sequence number and lock holder.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn status(&self, project: &str) -> Result<pb::ProjectStatus, ClientError> {
        Ok(self
            .client
            .clone()
            .get_project_status(pb::GetProjectStatusRequest {
                project_id: project.to_owned(),
            })
            .await?
            .into_inner())
    }

    /// The server's official risks, to check this engine's numbers against
    /// or to show when the engines differ.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn risks(&self, project: &str) -> Result<pb::GetRisksResponse, ClientError> {
        Ok(self
            .client
            .clone()
            .get_risks(pb::GetRisksRequest {
                project_id: project.to_owned(),
            })
            .await?
            .into_inner())
    }
    // ---- external connectors (job 094, INT-03, INT-04) ----

    /// Admin only. Creates or updates a server-side external connector.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn set_connector(
        &self,
        request: pb::SetConnectorRequest,
    ) -> Result<pb::ConnectorInfo, ClientError> {
        Ok(self
            .client
            .clone()
            .set_connector(request)
            .await?
            .into_inner())
    }

    /// Admin only. Removes a configured connector by ID.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn remove_connector(&self, id: &str) -> Result<(), ClientError> {
        self.client
            .clone()
            .remove_connector(pb::RemoveConnectorRequest { id: id.to_owned() })
            .await?;
        Ok(())
    }

    /// Admin only. Lists redacted summaries of configured connectors.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn list_connectors(&self) -> Result<Vec<pb::ConnectorInfo>, ClientError> {
        Ok(self
            .client
            .clone()
            .list_connectors(pb::ListConnectorsRequest {})
            .await?
            .into_inner()
            .connectors)
    }

    /// Admin only. Sets a project's field mapping for a connector.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn set_project_connector_mapping(
        &self,
        request: pb::SetProjectConnectorMappingRequest,
    ) -> Result<(), ClientError> {
        self.client
            .clone()
            .set_project_connector_mapping(request)
            .await?;
        Ok(())
    }

    /// Pushes a requirement or security control to the mapped connector and links
    /// the created issue in the project. Needs the edit lease.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn push_connector_item(
        &self,
        project_id: &str,
        lock_token: &str,
        target_kind: &str,
        target_id: &str,
    ) -> Result<pb::PushConnectorItemResponse, ClientError> {
        Ok(self
            .client
            .clone()
            .push_connector_item(self.write_request(pb::PushConnectorItemRequest {
                project_id: project_id.to_owned(),
                lock_token: lock_token.to_owned(),
                target_kind: target_kind.to_owned(),
                target_id: target_id.to_owned(),
            }))
            .await?
            .into_inner())
    }

    /// Pulls current statuses for linked issues and updates their external refs.
    /// Needs the edit lease.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn pull_connector_statuses(
        &self,
        project_id: &str,
        lock_token: &str,
    ) -> Result<pb::PullConnectorStatusesResponse, ClientError> {
        Ok(self
            .client
            .clone()
            .pull_connector_statuses(self.write_request(pb::PullConnectorStatusesRequest {
                project_id: project_id.to_owned(),
                lock_token: lock_token.to_owned(),
            }))
            .await?
            .into_inner())
    }

    // ---- service accounts (job 106, INT-07) ----

    /// Admin only. Issues a scoped API token (`read`, `propose`, `write`).
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn create_service_token(
        &self,
        request: pb::CreateServiceTokenRequest,
    ) -> Result<pb::CreateServiceTokenResponse, ClientError> {
        Ok(self
            .client
            .clone()
            .create_service_token(request)
            .await?
            .into_inner())
    }

    /// Admin only. Lists redacted metadata for all service tokens.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn list_service_tokens(&self) -> Result<Vec<pb::ServiceTokenInfo>, ClientError> {
        Ok(self
            .client
            .clone()
            .list_service_tokens(pb::ListServiceTokensRequest {})
            .await?
            .into_inner()
            .tokens)
    }

    /// Admin only. Revokes a service token by ID.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn revoke_service_token(&self, id: &str) -> Result<(), ClientError> {
        self.client
            .clone()
            .revoke_service_token(pb::RevokeServiceTokenRequest { id: id.to_owned() })
            .await?;
        Ok(())
    }

    // ---- AI gateway (jobs 088, 090, 091, 093) ----

    /// Admin only. Enables or disables the server-side AI gateway.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn set_ai_gateway_enabled(&self, enabled: bool) -> Result<bool, ClientError> {
        Ok(self
            .client
            .clone()
            .set_ai_gateway_enabled(pb::SetAiGatewayEnabledRequest { enabled })
            .await?
            .into_inner()
            .enabled)
    }

    /// Admin only. Configures an AI provider with an encrypted API key.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn set_ai_provider(
        &self,
        request: pb::SetAiProviderRequest,
    ) -> Result<pb::AiProviderInfo, ClientError> {
        Ok(self
            .client
            .clone()
            .set_ai_provider(request)
            .await?
            .into_inner())
    }

    /// Admin only. Lists redacted summaries of configured AI providers.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn list_ai_providers(&self) -> Result<pb::ListAiProvidersResponse, ClientError> {
        Ok(self
            .client
            .clone()
            .list_ai_providers(pb::ListAiProvidersRequest {})
            .await?
            .into_inner())
    }

    /// Admin only. Sets a routing policy rule for a classification and feature.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn set_ai_policy(&self, request: pb::SetAiPolicyRequest) -> Result<(), ClientError> {
        self.client.clone().set_ai_policy(request).await?;
        Ok(())
    }

    /// Admin only. Says how confidential a project is: `"public"`,
    /// `"internal"`, `"confidential"` or `"restricted"`, which every project
    /// is until then.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn set_ai_classification(
        &self,
        project_id: &str,
        classification: &str,
    ) -> Result<(), ClientError> {
        self.client
            .clone()
            .set_ai_classification(pb::SetAiClassificationRequest {
                project_id: project_id.to_owned(),
                classification: classification.to_owned(),
            })
            .await?;
        Ok(())
    }

    /// Drafts a damage scenario proposal grounded in readable project context.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn draft_ai_damage(
        &self,
        project_id: &str,
        asset_name: &str,
        hint: &str,
    ) -> Result<pb::DraftAiDamageResponse, ClientError> {
        Ok(self
            .client
            .clone()
            .draft_ai_damage(pb::DraftAiDamageRequest {
                project_id: project_id.to_owned(),
                asset_name: asset_name.to_owned(),
                hint: hint.to_owned(),
            })
            .await?
            .into_inner())
    }

    /// Suggests a threat scenario for each asset property nothing threatens
    /// yet, with the ops that add it.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn suggest_ai_threats(
        &self,
        project_id: &str,
        scope_hint: &str,
    ) -> Result<pb::SuggestAiThreatsResponse, ClientError> {
        Ok(self
            .client
            .clone()
            .suggest_ai_threats(pb::SuggestAiThreatsRequest {
                project_id: project_id.to_owned(),
                scope_hint: scope_hint.to_owned(),
            })
            .await?
            .into_inner())
    }

    /// Proposes what the analysis may have missed: `"threats"`, `"damages"`,
    /// the reasons of those that are there (`"threat_reasons"`, `"damage_reasons"`),
    /// or `"paths"` through the attack tree of `threat_id`. Ideas titled as in
    /// `seen` do not come back.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn propose_ai_missed(
        &self,
        project_id: &str,
        kind: &str,
        threat_id: &str,
        seen: Vec<String>,
    ) -> Result<pb::ProposeAiMissedResponse, ClientError> {
        Ok(self
            .client
            .clone()
            .propose_ai_missed(pb::ProposeAiMissedRequest {
                project_id: project_id.to_owned(),
                kind: kind.to_owned(),
                threat_id: threat_id.to_owned(),
                seen,
            })
            .await?
            .into_inner())
    }

    /// Drafts a rating rationale proposal.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn draft_ai_rating_rationale(
        &self,
        project_id: &str,
        subject_name: &str,
        rating_summary: &str,
    ) -> Result<pb::DraftAiRatingRationaleResponse, ClientError> {
        Ok(self
            .client
            .clone()
            .draft_ai_rating_rationale(pb::DraftAiRatingRationaleRequest {
                project_id: project_id.to_owned(),
                subject_name: subject_name.to_owned(),
                rating_summary: rating_summary.to_owned(),
            })
            .await?
            .into_inner())
    }

    /// Drafts a report executive summary verified against deterministic engine counts.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn draft_ai_report_summary(
        &self,
        project_id: &str,
    ) -> Result<pb::DraftAiReportSummaryResponse, ClientError> {
        Ok(self
            .client
            .clone()
            .draft_ai_report_summary(pb::DraftAiReportSummaryRequest {
                project_id: project_id.to_owned(),
            })
            .await?
            .into_inner())
    }

    /// Proposes a description translation for human review without modifying the project.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn translate_ai_description(
        &self,
        project_id: &str,
        target_kind: &str,
        target_id: &str,
        target_lang: &str,
    ) -> Result<pb::TranslateAiDescriptionResponse, ClientError> {
        Ok(self
            .client
            .clone()
            .translate_ai_description(pb::TranslateAiDescriptionRequest {
                project_id: project_id.to_owned(),
                target_kind: target_kind.to_owned(),
                target_id: target_id.to_owned(),
                target_lang: target_lang.to_owned(),
            })
            .await?
            .into_inner())
    }

    /// Records whether a human accepted or rejected an AI proposal in the audit log.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`].
    pub async fn record_ai_decision(
        &self,
        audit_id: u64,
        accepted: bool,
    ) -> Result<(), ClientError> {
        self.client
            .clone()
            .record_ai_decision(pb::RecordAiDecisionRequest { audit_id, accepted })
            .await?;
        Ok(())
    }
}

/// The unauthenticated part of the API: how to log in, and logging in.
#[derive(Clone)]
pub struct Public {
    client: AccountsClient<Transport>,
}

/// How a server wants its users to log in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoginMethod {
    /// User name and password.
    Password,
    /// Company single sign-on.
    Oidc {
        /// Issuer URL.
        issuer: String,
        /// The desktop app's client ID.
        client_id: String,
        /// The API resource, if the provider needs one.
        resource: Option<String>,
    },
    /// Development header login.
    Development,
}

/// The answer of `GetLoginOptions`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoginOptions {
    /// The method.
    pub method: LoginMethod,
    /// Shown on the login screen.
    pub server_name: String,
    /// A user name and password are accepted too. For a company login this
    /// follows the admin setting (job 045); the app offers the password form
    /// only when it is set.
    pub password_enabled: bool,
}

/// A password session as the server opened it.
#[derive(Clone, Debug)]
pub struct PasswordSession {
    /// The bearer token. Secret.
    pub token: String,
    /// How long it lasts.
    pub expires_in: Duration,
    /// Who logged in.
    pub user: pb::UserInfo,
}

impl Public {
    /// Connects to `url` with `kind`.
    ///
    /// # Errors
    ///
    /// [`ClientError::Transport`].
    pub async fn connect(url: &str, kind: TransportKind) -> Result<Self, ClientError> {
        let transport = Transport::connect(url, kind).await?;
        Ok(Public {
            client: AccountsClient::new(transport).max_decoding_message_size(64 * 1024),
        })
    }

    /// How to log in to this server.
    ///
    /// # Errors
    ///
    /// Any [`ClientError`]; an old server without the `Accounts` service
    /// answers `UNIMPLEMENTED`.
    pub async fn login_options(&self) -> Result<LoginOptions, ClientError> {
        use pb::get_login_options_response::Method;
        let r = self
            .client
            .clone()
            .get_login_options(pb::GetLoginOptionsRequest {})
            .await?
            .into_inner();
        let method = match r.method() {
            Method::Password => LoginMethod::Password,
            Method::Oidc => LoginMethod::Oidc {
                issuer: r.oidc_issuer.clone(),
                client_id: r.oidc_client_id.clone(),
                resource: Some(r.oidc_resource.clone()).filter(|s| !s.is_empty()),
            },
            Method::Development => LoginMethod::Development,
            Method::Unspecified => {
                return Err(ClientError::Protocol(
                    "the server names no login method".into(),
                ));
            }
        };
        Ok(LoginOptions {
            method,
            server_name: r.server_name,
            password_enabled: r.password_enabled,
        })
    }

    /// Logs in with a user name and password.
    ///
    /// # Errors
    ///
    /// [`ServerCode::InvalidCredentials`](crate::error::ServerCode::InvalidCredentials),
    /// [`ServerCode::Throttled`](crate::error::ServerCode::Throttled), or any
    /// other [`ClientError`].
    pub async fn log_in(
        &self,
        username: &str,
        password: &str,
        client_name: &str,
    ) -> Result<PasswordSession, ClientError> {
        let r = self
            .client
            .clone()
            .log_in(pb::LogInRequest {
                username: username.to_owned(),
                password: password.to_owned(),
                client_name: client_name.to_owned(),
            })
            .await?
            .into_inner();
        if !r.session_token.starts_with("ats_") || r.session_token.len() > 128 {
            return Err(ClientError::Protocol(
                "the session token is malformed".into(),
            ));
        }
        Ok(PasswordSession {
            token: r.session_token,
            expires_in: Duration::from_millis(r.expires_in_ms),
            user: r
                .user
                .ok_or_else(|| ClientError::Protocol("no user in the answer".into()))?,
        })
    }
}

/// Password login credentials: sends the session token as a bearer token
/// only to its bound API origin. Clearing the token does not unbind it.
/// The token lives in memory here; the shell may also keep it in the OS
/// keychain so the next start needs no password.
#[derive(Default)]
pub struct PasswordLogin {
    state: std::sync::RwLock<PasswordLoginState>,
}

#[derive(Default)]
struct PasswordLoginState {
    origin: Option<Origin>,
    token: Option<String>,
}

impl PasswordLogin {
    /// No session yet: every call answers "login required".
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Uses this session token for `server`, binding this login on first use.
    /// Passing `None` clears the token but keeps the origin binding.
    ///
    /// # Errors
    ///
    /// [`aegis_auth::AuthError::Http`] if the URL is invalid or attempts to
    /// retarget an already bound login. The previous state is left intact.
    pub fn set(&self, server: &str, token: Option<String>) -> Result<(), aegis_auth::AuthError> {
        self.bound_state(server)?.token = token;
        Ok(())
    }

    /// Bind before accessing remembered credentials, even if none are found.
    pub(crate) fn bind(&self, server: &str) -> Result<(), aegis_auth::AuthError> {
        drop(self.bound_state(server)?);
        Ok(())
    }

    fn bound_state(
        &self,
        server: &str,
    ) -> Result<std::sync::RwLockWriteGuard<'_, PasswordLoginState>, aegis_auth::AuthError> {
        let origin = Origin::parse(server)?;
        let mut state = self
            .state
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(bound) = &state.origin
            && *bound != origin
        {
            return Err(OriginError::Mismatch.into());
        }
        state.origin = Some(origin);
        Ok(state)
    }

    /// Forgets the in-memory token without allowing a different origin.
    pub fn clear(&self) {
        self.state
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .token = None;
    }

    /// Whether a session token is held.
    #[must_use]
    pub fn has_token(&self) -> bool {
        self.state
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .token
            .is_some()
    }
}

impl CredentialProvider for PasswordLogin {
    async fn credentials(
        &self,
        _method: &str,
        url: &str,
    ) -> Result<aegis_auth::Credentials, aegis_auth::AuthError> {
        let state = self
            .state
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state
            .origin
            .as_ref()
            .ok_or(aegis_auth::AuthError::LoginRequired)?
            .check(url)?;
        let token = state
            .token
            .as_ref()
            .ok_or(aegis_auth::AuthError::LoginRequired)?;
        Ok(aegis_auth::Credentials {
            authorization: format!("Bearer {token}"),
            dpop: None,
            extra: Vec::new(),
        })
    }
}

/// The development login: sends a user name header that a development
/// server (`AEGIS_DEV_AUTH=1`) trusts. Never use it against a real server.
pub struct DevLogin {
    user: String,
    admin: bool,
}

impl DevLogin {
    /// A development identity.
    #[must_use]
    pub fn new(user: &str, admin: bool) -> Self {
        DevLogin {
            user: user.to_owned(),
            admin,
        }
    }
}

impl CredentialProvider for DevLogin {
    async fn credentials(
        &self,
        _method: &str,
        _url: &str,
    ) -> Result<aegis_auth::Credentials, aegis_auth::AuthError> {
        let mut extra = vec![("x-aegis-dev-user", self.user.clone())];
        if self.admin {
            extra.push(("x-aegis-dev-admin", "1".to_owned()));
        }
        Ok(aegis_auth::Credentials {
            authorization: String::new(),
            dpop: None,
            extra,
        })
    }
}
