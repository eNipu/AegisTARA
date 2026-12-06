//! Permission-enforced Model Context Protocol (MCP) server exposing read and
//! propose tools to company AI assistants (AI-10, job 097).
//!
//! Speaks JSON-RPC 2.0 (`protocolVersion: "2024-11-05"`) over any transport
//! (stdio via `aegis-mcp` or HTTP). Every tool call checks the caller's
//! [`Principal`] against [`Access`]:
//! - Read tools require [`Permission::Read`] on the target project.
//! - Propose tools require [`Permission::Write`] on the target project and
//!   **never** mutate stored project state directly — they return validated,
//!   structured [`McpProposal`] objects marked `provenance: "ai"` and
//!   `requires_human_review: true` for human acceptance through suggestion branches.

use std::sync::Arc;

use aegis_model::library::{FacetFilter, LibraryPack};
use aegis_model::{AssetId, Project};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::access::{Access, Permission};
use crate::actor::Loaded;
use crate::ai_gateway::wave1::EngineCounts;
use crate::auth::Principal;
use crate::ids::ProjectId;
use crate::methodologies::Methodologies;
use crate::semantic_search::{MultilingualHashEmbedder, SemanticIndex};
use crate::store::ProjectStore;

/// MCP protocol version advertised during `initialize`.
pub const MCP_PROTOCOL_VERSION: &str = "2024-11-05";

/// JSON-RPC error code returned when the caller lacks required project permissions.
pub const ERR_FORBIDDEN: i64 = -32003;

/// JSON-RPC error code for unknown method or tool.
pub const ERR_METHOD_NOT_FOUND: i64 = -32601;

/// JSON-RPC error code for invalid request or tool parameters.
pub const ERR_INVALID_PARAMS: i64 = -32602;

/// JSON-RPC error code for malformed JSON.
pub const ERR_PARSE_ERROR: i64 = -32700;

/// JSON-RPC error code for internal store/decode errors.
pub const ERR_INTERNAL: i64 = -32603;

/// Maximum number of projects listed in one `aegis_list_projects` call.
const MAX_LIST_PROJECTS: usize = 200;

/// Maximum number of library search hits returned in one call.
const MAX_SEARCH_HITS: usize = 25;

/// A validated, non-mutating proposal returned by MCP propose tools for human review.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpProposal {
    /// Unique identifier of this proposal.
    pub proposal_id: String,
    /// Target project ID.
    pub project_id: String,
    /// Proposal operation kind (e.g. `"add_damage_scenario"`, `"add_threat_scenario"`).
    pub kind: String,
    /// Subject of the authenticated caller who generated the proposal.
    pub proposed_by: String,
    /// Always `"ai"` so accepted edits carry AI provenance (D6).
    pub provenance: String,
    /// Always `true`: MCP proposals never mutate projects without human review.
    pub requires_human_review: bool,
    /// Structured proposed fields validated against the target project.
    pub payload: Value,
}

#[derive(Debug, Deserialize)]
struct JsonRpcRequest {
    #[allow(dead_code)]
    jsonrpc: Option<String>,
    #[serde(default)]
    id: Option<Value>,
    method: String,
    #[serde(default)]
    params: Value,
}

/// Permission-enforced MCP server backed by a [`ProjectStore`], [`Access`] table,
/// [`Methodologies`] registry, and hybrid multilingual [`SemanticIndex`].
pub struct McpServer<S: ProjectStore> {
    store: Arc<S>,
    access: Access,
    methodologies: Arc<Methodologies>,
    library: Arc<LibraryPack>,
    semantic: SemanticIndex,
}

impl<S: ProjectStore> McpServer<S> {
    /// Creates an MCP server with the built-in methodologies and demo library pack.
    ///
    /// # Errors
    ///
    /// Returns an error string if the built-in methodologies or semantic index
    /// fail to initialize.
    pub fn new(store: Arc<S>, access: Access) -> Result<Self, String> {
        let methodologies =
            Arc::new(Methodologies::builtin().map_err(|e| format!("methodologies: {e}"))?);
        let library = Arc::new(LibraryPack::builtin_demo());
        Self::with_parts(store, access, methodologies, library)
    }

    /// Creates an MCP server with explicit methodologies and library pack.
    ///
    /// # Errors
    ///
    /// Returns an error string if the semantic index fails to build.
    pub fn with_parts(
        store: Arc<S>,
        access: Access,
        methodologies: Arc<Methodologies>,
        library: Arc<LibraryPack>,
    ) -> Result<Self, String> {
        let semantic =
            SemanticIndex::build_default(&library).map_err(|e| format!("semantic index: {e}"))?;
        Ok(Self {
            store,
            access,
            methodologies,
            library,
            semantic,
        })
    }

    /// Handles a single JSON-RPC 2.0 MCP message on behalf of `principal`.
    ///
    /// Returns `None` for JSON-RPC notifications (messages without an `id`),
    /// otherwise returns the serialized JSON-RPC response string.
    pub async fn handle_request(&self, principal: &Principal, raw_json: &str) -> Option<String> {
        let req: JsonRpcRequest = match serde_json::from_str(raw_json) {
            Ok(r) => r,
            Err(e) => {
                return Some(error_response(
                    Value::Null,
                    ERR_PARSE_ERROR,
                    &format!("invalid JSON-RPC payload: {e}"),
                ));
            }
        };
        let id = req.id?;

        let response = match req.method.as_str() {
            "initialize" => ok_response(
                id,
                json!({
                    "protocolVersion": MCP_PROTOCOL_VERSION,
                    "capabilities": {
                        "tools": { "listChanged": false }
                    },
                    "serverInfo": {
                        "name": "aegis-tara-mcp",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }),
            ),
            "ping" => ok_response(id, json!({})),
            "tools/list" => ok_response(id, json!({ "tools": tool_definitions() })),
            "tools/call" => self.handle_tool_call(principal, id, &req.params).await,
            other => error_response(
                id,
                ERR_METHOD_NOT_FOUND,
                &format!("unknown MCP method: {other}"),
            ),
        };
        Some(response)
    }

    async fn handle_tool_call(&self, principal: &Principal, id: Value, params: &Value) -> String {
        let Some(name) = params.get("name").and_then(Value::as_str) else {
            return error_response(id, ERR_INVALID_PARAMS, "missing tool name");
        };
        let args = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));

        let result = match name {
            "aegis_list_projects" => self.tool_list_projects(principal).await,
            "aegis_get_project_summary" => self.tool_get_project_summary(principal, &args).await,
            "aegis_list_problems" => self.tool_list_problems(principal, &args).await,
            "aegis_search_library" => self.tool_search_library(&args),
            "aegis_propose_damage_scenario" => self.tool_propose_damage(principal, &args).await,
            "aegis_propose_threat_scenario" => self.tool_propose_threat(principal, &args).await,
            other => Err((ERR_METHOD_NOT_FOUND, format!("unknown MCP tool: {other}"))),
        };

        match result {
            Ok(payload) => ok_response(
                id,
                json!({
                    "content": [{
                        "type": "text",
                        "text": payload.to_string()
                    }],
                    "structuredContent": payload,
                    "isError": false
                }),
            ),
            Err((code, msg)) => error_response(id, code, &msg),
        }
    }

    async fn load_authorized_project(
        &self,
        principal: &Principal,
        project_id_str: &str,
        permission: Permission,
    ) -> Result<(ProjectId, Project), (i64, String)> {
        let pid: ProjectId = project_id_str
            .parse()
            .map_err(|_| (ERR_INVALID_PARAMS, "invalid project_id".to_owned()))?;
        if !self.access.allows(pid, principal, permission) {
            return Err((
                ERR_FORBIDDEN,
                "forbidden: caller lacks required permission on project".to_owned(),
            ));
        }
        let loaded = self
            .store
            .load(pid)
            .await
            .map_err(|e| (ERR_INTERNAL, format!("store error: {e}")))?
            .ok_or_else(|| (ERR_INVALID_PARAMS, "project not found".to_owned()))?;
        let hosted = self
            .methodologies
            .get(&loaded.meta.methodology_key)
            .ok_or_else(|| {
                (
                    ERR_INTERNAL,
                    format!("unknown methodology {}", loaded.meta.methodology_key),
                )
            })?;
        let rebuilt = Loaded::rebuild(loaded, Arc::clone(&hosted.methodology))
            .map_err(|e| (ERR_INTERNAL, format!("project decode error: {e}")))?;
        Ok((pid, rebuilt.project().clone()))
    }

    async fn tool_list_projects(&self, principal: &Principal) -> Result<Value, (i64, String)> {
        let metas = self
            .store
            .list(MAX_LIST_PROJECTS)
            .await
            .map_err(|e| (ERR_INTERNAL, format!("store error: {e}")))?;
        let visible: Vec<Value> = metas
            .into_iter()
            .filter(|m| self.access.allows(m.id, principal, Permission::Read))
            .map(|m| {
                json!({
                    "project_id": m.id.to_string(),
                    "name": m.name,
                    "methodology_key": m.methodology_key,
                    "methodology_version": m.methodology_version,
                })
            })
            .collect();
        Ok(json!({ "projects": visible }))
    }

    async fn tool_get_project_summary(
        &self,
        principal: &Principal,
        args: &Value,
    ) -> Result<Value, (i64, String)> {
        let pid_str = req_str(args, "project_id")?;
        let (pid, project) = self
            .load_authorized_project(principal, pid_str, Permission::Read)
            .await?;
        let counts = EngineCounts::from_project(&project);
        let findings = project.lint();
        Ok(json!({
            "project_id": pid.to_string(),
            "components": counts.components,
            "assets": counts.assets,
            "damage_scenarios": counts.damage_scenarios,
            "threat_scenarios": counts.threat_scenarios,
            "controls": counts.controls,
            "requirements": counts.requirements,
            "problem_count": findings.len(),
        }))
    }

    async fn tool_list_problems(
        &self,
        principal: &Principal,
        args: &Value,
    ) -> Result<Value, (i64, String)> {
        let pid_str = req_str(args, "project_id")?;
        let (pid, project) = self
            .load_authorized_project(principal, pid_str, Permission::Read)
            .await?;
        let findings: Vec<Value> = project
            .lint()
            .into_iter()
            .map(|f| {
                json!({
                    "severity": format!("{:?}", f.severity()),
                    "rule": format!("{:?}", f.code()),
                })
            })
            .collect();
        Ok(json!({
            "project_id": pid.to_string(),
            "problems": findings,
        }))
    }

    fn tool_search_library(&self, args: &Value) -> Result<Value, (i64, String)> {
        let query = req_str(args, "query")?;
        let limit = args
            .get("limit")
            .and_then(Value::as_u64)
            .map_or(10, |n| usize::try_from(n).unwrap_or(10))
            .min(MAX_SEARCH_HITS);
        let hits = self
            .semantic
            .search(query, &FacetFilter::default(), &MultilingualHashEmbedder)
            .map_err(|e| (ERR_INTERNAL, format!("search error: {e}")))?;
        let items = self.library.items();
        let results: Vec<Value> = hits
            .into_iter()
            .take(limit)
            .filter_map(|h| {
                let it = items.get(h.index)?;
                Some(json!({
                    "name": it.name,
                    "tags": it.tags,
                    "combined_score": h.combined_score,
                    "ngram_score": h.ngram_score,
                    "semantic_score": h.semantic_score,
                }))
            })
            .collect();
        Ok(json!({
            "query": query,
            "hits": results,
        }))
    }

    async fn tool_propose_damage(
        &self,
        principal: &Principal,
        args: &Value,
    ) -> Result<Value, (i64, String)> {
        let pid_str = req_str(args, "project_id")?;
        let asset_str = req_str(args, "asset_id")?;
        let name = req_str(args, "name")?;
        let rationale = args
            .get("rationale")
            .and_then(Value::as_str)
            .unwrap_or_default();

        let (pid, project) = self
            .load_authorized_project(principal, pid_str, Permission::Write)
            .await?;
        let asset_id: AssetId = asset_str
            .parse()
            .map_err(|_| (ERR_INVALID_PARAMS, "invalid asset_id".to_owned()))?;
        if project.asset_idx(&asset_id).is_none() {
            return Err((
                ERR_INVALID_PARAMS,
                "target asset not found in project".to_owned(),
            ));
        }

        let proposal = McpProposal {
            proposal_id: Uuid::new_v4().to_string(),
            project_id: pid.to_string(),
            kind: "add_damage_scenario".to_owned(),
            proposed_by: principal.subject.to_string(),
            provenance: "ai".to_owned(),
            requires_human_review: true,
            payload: json!({
                "asset_id": asset_id.to_string(),
                "name": name,
                "rationale": rationale,
            }),
        };
        serde_json::to_value(proposal).map_err(|e| (ERR_INTERNAL, e.to_string()))
    }

    async fn tool_propose_threat(
        &self,
        principal: &Principal,
        args: &Value,
    ) -> Result<Value, (i64, String)> {
        let pid_str = req_str(args, "project_id")?;
        let asset_str = req_str(args, "asset_id")?;
        let name = req_str(args, "name")?;
        let stride = req_str(args, "stride_category")?;
        let catalog_ref = args
            .get("catalog_ref")
            .and_then(Value::as_str)
            .unwrap_or_default();

        let (pid, project) = self
            .load_authorized_project(principal, pid_str, Permission::Write)
            .await?;
        let asset_id: AssetId = asset_str
            .parse()
            .map_err(|_| (ERR_INVALID_PARAMS, "invalid asset_id".to_owned()))?;
        if project.asset_idx(&asset_id).is_none() {
            return Err((
                ERR_INVALID_PARAMS,
                "target asset not found in project".to_owned(),
            ));
        }

        let proposal = McpProposal {
            proposal_id: Uuid::new_v4().to_string(),
            project_id: pid.to_string(),
            kind: "add_threat_scenario".to_owned(),
            proposed_by: principal.subject.to_string(),
            provenance: "ai".to_owned(),
            requires_human_review: true,
            payload: json!({
                "asset_id": asset_id.to_string(),
                "name": name,
                "stride_category": stride,
                "catalog_ref": catalog_ref,
            }),
        };
        serde_json::to_value(proposal).map_err(|e| (ERR_INTERNAL, e.to_string()))
    }
}

fn req_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, (i64, String)> {
    args.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| {
            (
                ERR_INVALID_PARAMS,
                format!("missing or empty parameter '{key}'"),
            )
        })
}

fn ok_response(id: Value, result: Value) -> String {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result,
    })
    .to_string()
}

fn error_response(id: Value, code: i64, message: &str) -> String {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message,
        }
    })
    .to_string()
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "aegis_list_projects",
            "description": "List TARA projects readable by the authenticated caller.",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }
        },
        {
            "name": "aegis_get_project_summary",
            "description": "Return deterministic element and problem counts for an authorized project.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project_id": { "type": "string" }
                },
                "required": ["project_id"],
                "additionalProperties": false
            }
        },
        {
            "name": "aegis_list_problems",
            "description": "Run the deterministic completeness linter on an authorized project.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project_id": { "type": "string" }
                },
                "required": ["project_id"],
                "additionalProperties": false
            }
        },
        {
            "name": "aegis_search_library",
            "description": "Hybrid multilingual semantic and n-gram search over the attack tree library.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 25 }
                },
                "required": ["query"],
                "additionalProperties": false
            }
        },
        {
            "name": "aegis_propose_damage_scenario",
            "description": "Propose a new damage scenario for human review (requires Write permission; never mutates directly).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project_id": { "type": "string" },
                    "asset_id": { "type": "string" },
                    "name": { "type": "string" },
                    "rationale": { "type": "string" }
                },
                "required": ["project_id", "asset_id", "name"],
                "additionalProperties": false
            }
        },
        {
            "name": "aegis_propose_threat_scenario",
            "description": "Propose a new threat scenario with STRIDE and catalog citation for human review (requires Write permission; never mutates directly).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project_id": { "type": "string" },
                    "asset_id": { "type": "string" },
                    "name": { "type": "string" },
                    "stride_category": { "type": "string" },
                    "catalog_ref": { "type": "string" }
                },
                "required": ["project_id", "asset_id", "name", "stride_category"],
                "additionalProperties": false
            }
        }
    ])
}
