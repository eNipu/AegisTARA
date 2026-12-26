//! Integration tests for the permission-enforced MCP server (AI-10, 097).

use std::sync::Arc;

use aegis_model::{AssetId, Methodology, Op, Project};
use aegis_server::access::Access;
use aegis_server::auth::{AuthMethod, Principal};
use aegis_server::mcp::{ERR_FORBIDDEN, MCP_PROTOCOL_VERSION, McpServer};
use aegis_server::store::{ProjectMembership, ProjectMeta, ProjectStore};
use aegis_server::{MemoryStore, ProjectId};
use serde_json::{Value, json};

fn principal(sub: &str, admin: bool) -> Principal {
    Principal {
        subject: Arc::from(sub),
        issuer: None,
        user_id: None,
        admin,
        groups: Vec::new(),
        token: None,
        method: AuthMethod::Password,
    }
}

async fn seed_project(store: &MemoryStore) -> (ProjectId, AssetId, Vec<u8>) {
    let methodology = Arc::new(Methodology::iso21434_r155().expect("builtin methodology"));
    let mut project = Project::new(Arc::clone(&methodology));
    let asset_id = AssetId::new_v7();
    project
        .apply(Op::AddAsset {
            id: asset_id,
            name: "Brake Command Signal".into(),
            properties: methodology.all_properties(),
            provenance: aegis_model::Provenance::default(),
        })
        .expect("add asset");
    let mut snapshot = Vec::new();
    project.save(&mut snapshot).expect("save snapshot");
    let pid = ProjectId::new_v7();
    let meta = ProjectMeta {
        id: pid,
        name: "Brake ECU TARA".into(),
        methodology_key: methodology.key().to_owned(),
        methodology_version: methodology.version().to_owned(),
        created_ms: 1_700_000_000_000,
    };
    store
        .create(&meta, &snapshot)
        .await
        .expect("create project");
    (pid, asset_id, snapshot)
}

#[tokio::test]
async fn mcp_enforces_permissions_and_never_mutates_projects_on_propose() {
    let store = Arc::new(MemoryStore::new());
    let (pid, asset_id, original_snapshot) = seed_project(&store).await;

    let viewer = principal("viewer", false);
    let analyst = principal("analyst", false);
    let outsider = principal("outsider", false);

    let access = Access::new();
    access.set(&ProjectMembership {
        project: pid,
        member: viewer.qualified_member_key(),
        role: "viewer".into(),
    });
    access.set(&ProjectMembership {
        project: pid,
        member: analyst.qualified_member_key(),
        role: "analyst".into(),
    });

    let mcp = McpServer::new(Arc::clone(&store), access).expect("mcp server");

    // 1. initialize & tools/list
    let init: Value = serde_json::from_str(
        &mcp.handle_request(
            &viewer,
            &json!({"jsonrpc":"2.0","id":1,"method":"initialize"}).to_string(),
        )
        .await
        .expect("init reply"),
    )
    .expect("json");
    assert_eq!(init["result"]["protocolVersion"], MCP_PROTOCOL_VERSION);

    let list: Value = serde_json::from_str(
        &mcp.handle_request(
            &viewer,
            &json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}).to_string(),
        )
        .await
        .expect("tools/list reply"),
    )
    .expect("json");
    assert_eq!(
        list["result"]["tools"]
            .as_array()
            .expect("tools array")
            .len(),
        6
    );

    // 2. aegis_list_projects filters by Permission::Read
    let call_list = |id: u64| {
        json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":"aegis_list_projects","arguments":{}}})
            .to_string()
    };
    let viewer_projects: Value = serde_json::from_str(
        &mcp.handle_request(&viewer, &call_list(3))
            .await
            .expect("reply"),
    )
    .expect("json");
    assert_eq!(
        viewer_projects["result"]["structuredContent"]["projects"]
            .as_array()
            .expect("projects")
            .len(),
        1
    );
    let outsider_projects: Value = serde_json::from_str(
        &mcp.handle_request(&outsider, &call_list(4))
            .await
            .expect("reply"),
    )
    .expect("json");
    assert_eq!(
        outsider_projects["result"]["structuredContent"]["projects"]
            .as_array()
            .expect("projects")
            .len(),
        0
    );

    // 3. Read tools succeed for viewer, fail with ERR_FORBIDDEN for outsider.
    let summary_req = json!({
        "jsonrpc": "2.0",
        "id": 5,
        "method": "tools/call",
        "params": {
            "name": "aegis_get_project_summary",
            "arguments": { "project_id": pid.to_string() }
        }
    })
    .to_string();
    let viewer_summary: Value = serde_json::from_str(
        &mcp.handle_request(&viewer, &summary_req)
            .await
            .expect("reply"),
    )
    .expect("json");
    assert_eq!(viewer_summary["result"]["structuredContent"]["assets"], 1);

    let outsider_summary: Value = serde_json::from_str(
        &mcp.handle_request(&outsider, &summary_req)
            .await
            .expect("reply"),
    )
    .expect("json");
    assert_eq!(outsider_summary["error"]["code"], ERR_FORBIDDEN);

    // 4. Multilingual hybrid library search tool works.
    let search_req = json!({
        "jsonrpc": "2.0",
        "id": 6,
        "method": "tools/call",
        "params": {
            "name": "aegis_search_library",
            "arguments": { "query": "ファームウェア 改ざん", "limit": 5 }
        }
    })
    .to_string();
    let search_resp: Value = serde_json::from_str(
        &mcp.handle_request(&viewer, &search_req)
            .await
            .expect("reply"),
    )
    .expect("json");
    assert!(
        !search_resp["result"]["structuredContent"]["hits"]
            .as_array()
            .expect("hits")
            .is_empty()
    );

    // 5. Propose tools require Write permission: viewer is rejected, analyst succeeds,
    //    and stored project remains byte-for-byte unchanged.
    let propose_req = json!({
        "jsonrpc": "2.0",
        "id": 7,
        "method": "tools/call",
        "params": {
            "name": "aegis_propose_threat_scenario",
            "arguments": {
                "project_id": pid.to_string(),
                "asset_id": asset_id.to_string(),
                "name": "Spoofed CAN-FD braking command",
                "stride_category": "Spoofing",
                "catalog_ref": "UN-R155-4.3.1"
            }
        }
    })
    .to_string();

    let viewer_prop: Value = serde_json::from_str(
        &mcp.handle_request(&viewer, &propose_req)
            .await
            .expect("reply"),
    )
    .expect("json");
    assert_eq!(viewer_prop["error"]["code"], ERR_FORBIDDEN);

    let analyst_prop: Value = serde_json::from_str(
        &mcp.handle_request(&analyst, &propose_req)
            .await
            .expect("reply"),
    )
    .expect("json");
    let proposal = &analyst_prop["result"]["structuredContent"];
    assert_eq!(proposal["kind"], "add_threat_scenario");
    assert_eq!(proposal["provenance"], "ai");
    assert_eq!(proposal["requires_human_review"], true);
    assert_eq!(proposal["proposed_by"], "analyst");

    // Verify zero direct mutation of the stored project.
    let loaded = store.load(pid).await.expect("load").expect("exists");
    assert_eq!(loaded.snapshot.bytes, original_snapshot);
    assert!(loaded.ops.is_empty());
}
