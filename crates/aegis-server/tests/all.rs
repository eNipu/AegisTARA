//! Every test file of this crate as one program: linking it once instead of
//! once per file saves most of the time of a test run. A new file needs its two
//! lines here; `scripts/ci.sh` fails when they are missing.

mod common;

#[path = "ai_gateway.rs"]
mod ai_gateway;
#[path = "api.rs"]
mod api;
#[path = "cli.rs"]
mod cli;
#[path = "company_library_rpc.rs"]
mod company_library_rpc;
#[path = "company_library_store.rs"]
mod company_library_store;
#[path = "connector_framework.rs"]
mod connector_framework;
#[path = "connector_rpc.rs"]
mod connector_rpc;
#[path = "events.rs"]
mod events;
#[path = "folder.rs"]
mod folder;
#[path = "golden_eval.rs"]
mod golden_eval;
#[path = "golden_live.rs"]
mod golden_live;
#[path = "import.rs"]
mod import;
#[path = "jira_connector.rs"]
mod jira_connector;
#[path = "license.rs"]
mod license;
#[path = "login.rs"]
mod login;
#[path = "login_switch.rs"]
mod login_switch;
#[path = "mcp_server.rs"]
mod mcp_server;
#[path = "persistent_admin_state.rs"]
mod persistent_admin_state;
#[path = "plugin_api.rs"]
mod plugin_api;
#[path = "postgres.rs"]
mod postgres;
#[path = "registry.rs"]
mod registry;
#[path = "review.rs"]
mod review;
#[path = "review_rpc.rs"]
mod review_rpc;
#[path = "semantic_search.rs"]
mod semantic_search;
#[path = "service_token_auth.rs"]
mod service_token_auth;
