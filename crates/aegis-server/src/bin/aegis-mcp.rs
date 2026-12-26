//! Stdio MCP server binary (`aegis-mcp`) exposing permission-enforced read and
//! propose tools to AI assistants (AI-10, job 097).
//!
//! Environment variables:
//! - `AEGIS_MCP_STORE_DIR`: path to a `FolderStore` directory (optional; uses an
//!   empty in-memory store when unset, useful for library-only search).
//! - `AEGIS_MCP_SUBJECT`: caller subject string (default `"mcp-local"`).
//! - `AEGIS_MCP_ADMIN`: `"1"` to grant local admin scope, `"0"` (default) for
//!   explicit membership-only access.

#![forbid(unsafe_code)]

use std::io::{BufRead as _, Write as _};
use std::process::ExitCode;
use std::sync::Arc;

use aegis_server::access::Access;
use aegis_server::auth::AuthMethod;
use aegis_server::mcp::McpServer;
use aegis_server::{FolderStore, MemoryStore, Principal};

async fn run_stdio<S: aegis_server::ProjectStore>(
    server: McpServer<S>,
    principal: Principal,
) -> Result<(), String> {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let line = line.map_err(|e| format!("stdin read: {e}"))?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(reply) = server.handle_request(&principal, trimmed).await {
            writeln!(stdout, "{reply}").map_err(|e| format!("stdout write: {e}"))?;
            stdout.flush().map_err(|e| format!("stdout flush: {e}"))?;
        }
    }
    Ok(())
}

#[tokio::main]
async fn main() -> ExitCode {
    let subject = std::env::var("AEGIS_MCP_SUBJECT").unwrap_or_else(|_| "mcp-local".to_owned());
    let admin = std::env::var("AEGIS_MCP_ADMIN").is_ok_and(|v| v == "1" || v == "true");
    let principal = Principal {
        subject: Arc::from(subject.as_str()),
        issuer: None,
        user_id: None,
        admin,
        groups: Vec::new(),
        token: None,
        method: AuthMethod::Password,
    };
    let access = Access::new();

    let result = if let Ok(dir) = std::env::var("AEGIS_MCP_STORE_DIR") {
        match FolderStore::open(&dir) {
            Ok(store) => match McpServer::new(Arc::new(store), access) {
                Ok(srv) => run_stdio(srv, principal).await,
                Err(e) => Err(e),
            },
            Err(e) => Err(format!("open store {dir}: {e}")),
        }
    } else {
        match McpServer::new(Arc::new(MemoryStore::new()), access) {
            Ok(srv) => run_stdio(srv, principal).await,
            Err(e) => Err(e),
        }
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("aegis-mcp error: {e}");
            ExitCode::from(1)
        }
    }
}
