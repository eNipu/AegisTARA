//! AegisTARA server: a gRPC API over the `aegis-model` engine.
//!
//! The server is the source of truth for projects. A client edits by
//! sending typed ops; the server checks the edit lease, decodes each op with
//! the capped decoder, applies it through `Project::apply` (the same engine
//! the client embeds), and stores it. Design and
//! numbers: `docs/adr/0026-server-skeleton.md`.
//!
//! Layers, bottom up:
//!
//! - [`store`]: persistence behind the [`ProjectStore`] trait.
//! - [`lease`]: the edit lease state machine (decision D4).
//! - [`actor`]: one task per open project (rule C1).
//! - [`registry`]: loads and finds actors.
//! - [`service`]: the tonic service; maps requests to actors and errors to
//!   status codes.
//!
//! [`ai_gateway`] runs the AI features. [`golden`] is the gate in front of
//! them: a feature runs only with a prompt and model that passed a golden run
//! ([`golden_live`]).

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod access;
pub mod accounts;
pub mod actor;
pub mod ai_gateway;
pub mod auth;
pub mod auth_layer;
pub mod call_limit;
pub mod config;
pub mod connector;
pub mod error;
pub mod github_bridge;
pub mod golden;
pub mod golden_harness;
pub mod golden_live;
pub mod health;
pub mod identity;
pub mod ids;
pub mod import;
pub mod lease;
pub mod license;
pub mod mcp;
pub mod methodologies;
mod private_file;
pub mod registry;
pub mod semantic_search;
pub mod server;
pub mod service;
pub mod service_accounts;
pub mod store;

pub use auth::Principal;
pub use config::ServerConfig;
pub use error::ServerError;
pub use identity::{ExternalIdentity, IdentityDirectory, UserId};
pub use ids::ProjectId;
pub use import::{ImportError, ImportReport};
pub use license::LicenseGate;
pub use registry::Registry;
pub use service::AegisService;
pub use store::{FolderStore, MemoryStore, PostgresStore, ProjectStore};

/// The generated protobuf messages and gRPC service (the `aegis-proto` crate).
pub use aegis_proto as pb;
