# AegisTARA — Current-State Architecture Overview

- **Status:** Release 1.0 candidate, 2026-12-19. The GPUI desktop app (`aegis-workbench`) is the only desktop app since 2026-11-29 (D44, ADR 0077); the Slint app is kept only on branch `slint-shell`.
- **Scope:** The entry point for the eight workspace crates, the two ways the desktop app works (a workspace folder on the computer, or a project on a company server), where the saved state lives, identity, methodology and engine compatibility, and deployment boundaries.
- **1.0 scope:** the desktop app in local-folder mode and against a hosted server, reports, the server image, and AI suggestions from a language model on the server's own host (optional, off by default). Jira connectors, service tokens, composite projects and the other AI helpers (rating, summary and translation drafts) have code but no screen; they are not part of 1.0 (`factory/backlog.md`, Release 1.0 queue).
- **Deep dives:** [`docs/architecture.md`](architecture.md) for struct-level detail and [`docs/adr/`](adr/) for the decision records.

---

## 1. Workspace topology (8 crates)

Defined in the root [`Cargo.toml`](../Cargo.toml) (`members = ["crates/*"]`, Rust edition 2024, MSRV `1.100.1`, one `[workspace.package]` version printed by `scripts/version.sh`):

| Crate | Role | Key entry points / tests |
|---|---|---|
| [`aegis-model`](../crates/aegis-model) | Deterministic TARA domain model, DAG attack-tree evaluation, explain-why, lint, diff, methodology pack pins, compatibility contract, snapshot / op-log / workspace-file persistence | `src/{lib.rs,project.rs,compat.rs,methodology/mod.rs,store/}` · tests: `methodology_pins.rs`, `store.rs`, `workspace.rs` |
| [`aegis-proto`](../crates/aegis-proto) | Shared gRPC/Protobuf schema (`aegis.v1`) and metadata header constants (`x-aegis-error`, `x-aegis-current-seq`, `x-aegis-engine-semantics`, `x-aegis-protocol-version`) | `proto/aegis/v1/aegis.proto`, `src/lib.rs` |
| [`aegis-auth`](../crates/aegis-auth) | OIDC authorization code + PKCE, DPoP proofs (RFC 9449), JWT/JWKS validation per issuer, OS keychain store, shared rustls config | `src/{lib.rs,validate.rs,layer.rs,tls.rs}` |
| [`aegis-license`](../crates/aegis-license) | Ed25519 offline license files, grace period, seat ledger, signed update manifests | `src/lib.rs` |
| [`aegis-server`](../crates/aegis-server) | Single-instance modular-monolith gRPC / gRPC-Web server: one actor per open project, edit lease (D4), `PostgresStore` (production), `FolderStore` and `MemoryStore`, hash-chained audit and event logs, qualified identity directory, compatibility write guard | `src/{main.rs,service.rs,registry.rs,actor.rs,identity.rs,methodologies.rs,store/,accounts/}` · tests: `api.rs`, `cli.rs`, `folder.rs`, `postgres.rs` |
| [`aegis-canvas`](../crates/aegis-canvas) | Toolkit-agnostic attack-tree layout (Buchheim), detail levels and minimap, traceability graph, item data-flow diagram, R-tree hit testing, display list, SVG adapter, screen-reader text | `src/lib.rs` · tests: `detail.rs` |
| [`aegis-client`](../crates/aegis-client) | Toolkit-agnostic client core: origin-bound sign-in, `Connection` with compatibility headers, `Session` (optimistic hosted editing and the drain handshake), `Workspace`, view models for every tab, versions, reports (HTML, PDF, DOCX, XLSX, CSV risk register, SVG), English and Japanese catalogs | `src/{connection.rs,session.rs,signin/flow.rs,workspace.rs,versions.rs,report/}` · tests: `auth_origin.rs`, `session.rs`, `engine_compatibility.rs`, `report_evidence.rs` |
| [`aegis-workbench`](../crates/aegis-workbench) | The GPUI desktop app: start screen (local folder, license, company server), project explorer, tabs for every TARA step, inspector, attack-tree canvas, item schematic and sketch, versions, reports, app and project settings, administration, update check, legacy-folder conversion | `src/app/{shell.rs,workbench.rs,files.rs,hosted.rs,server.rs,start.rs}`, `src/{local.rs,convert.rs}` · tests: `folder_view.rs`, `hosted_edit.rs`, `hosted_leave.rs`, `start_server.rs`, `v3_workbench_ui.rs` |

The workbench builds and its tests run on macOS and Windows only (the `workbench-gui` CI matrix); Linux CI builds and tests every other crate.

---

## 2. Runtime modes, saved state and recovery

```mermaid
flowchart LR
    subgraph GPUI["aegis-workbench (GPUI desktop app)"]
        GP_L["Local folder mode\nWorkspace files on disk"]
        GP_H["Hosted mode\nSession -> gRPC / gRPC-Web"]
    end

    subgraph Server["aegis-server (single active instance)"]
        REG["Registry (1 actor per project)"]
        PG["PostgresStore\n(customer deployment)"]
        FS["FolderStore\n(development and tests)"]
    end

    GP_L --> WF["aegis.json + entity JSON files\n(save journal, versions in history/)"]
    GP_H --> REG
    REG --> PG
    REG --> FS
```

| Mode | Where the saved state lives | Write / save path | Recovery on failure | Source / test proof |
|---|---|---|---|---|
| **Local folder** | The workspace file set on disk (`aegis.json` + entity files, ADR 0065 / 0071), locked while open | Edits are applied and confirmed locally (`src/local.rs`). `commit_active_editors()` flushes open cell drafts; Save writes only workspace file-set paths through the save journal. Versions are saved copies in the folder's history (job 203, D40). | A failed save keeps the unsaved state; every replacement of the open workspace (close, quit, open another, start a server project) goes through Save / Don't save / Cancel. Entering local mode cancels an in-flight server download. | `src/app/{files.rs,table_edit.rs,shell.rs}` · tests: `folder_view.rs`, `versions_view.rs`, `local.rs` |
| **Hosted** (company server) | The server's `PostgresStore` (snapshot + gap-free op log + hash-chained audit) | The workbench's workspace is a read-only copy of the session's project; every edit, undo, redo and lock change is a `Command` to the shared `Session` (job 225). The session takes the edit lease (D4, 2 min), applies ops optimistically and submits them with `SubmitOps`. Close, project switch, disconnect and quit run `Session::drain_and_shutdown`. | On an uncertain store commit the server unloads and reloads the actor and reconciles repeat submissions; the client reloads on `StaleBase` or `LockInvalid`. The leave dialog says unconfirmed changes "may be lost". | `src/app/hosted.rs`, `crates/aegis-client/src/session.rs`, `crates/aegis-server/src/{actor.rs,registry.rs,store/postgres.rs}` · tests: `hosted_edit.rs`, `hosted_leave.rs`, `crates/aegis-client/tests/session.rs`, `crates/aegis-server/tests/postgres.rs` |
| **Legacy folder** (made by the Slint app's standalone mode) | A `FolderStore` folder (`manifest.json` + snapshots + op log) | Opened read-only and converted into a new workspace folder, with its saved versions; the original folder is never changed (ADR 0078). | Conversion stops with a plain reason on any unreadable or unverifiable part. | `src/convert.rs` · tests: `convert.rs`, `convert_versions.rs`, `convert_fixtures.rs` |

The Slint app's embedded loopback server is gone; local work no longer runs a server process.

---

## 3. Security, identity and compatibility boundaries

1. **Deployment topology (single active hosted instance + TLS):**
   - `aegis-server` is a single-instance modular monolith (one in-process actor and edit lease per open project; no multi-replica coordination).
   - Production terminates TLS at a reverse proxy or in the server, and connects to PostgreSQL with `AEGIS_DB_TLS=encrypt|verify` (`docs/deployment.md`).
   - **Production auth guard (221):** development authentication (`AEGIS_AUTH=dev`, `AEGIS_DEV_AUTH=1`) is compiled out of release binaries and the customer image (`deploy/Dockerfile`, `deploy/verify-image.sh`); with the `dev-auth` Cargo feature it is limited to loopback (`crates/aegis-server/tests/cli.rs`, `SECURITY.md`).
2. **Authentication origin isolation (214, ADR 0072):** sign-in attempts carry an attempt generation and a normalized origin; late results after a server change or sign-out are dropped, and credentials are never sent to or stored for another origin (`crates/aegis-client/tests/auth_origin.rs`).
3. **Qualified identities (220, ADR 0073):** local accounts and OIDC `(issuer, sub)` identities map to opaque internal user IDs; equal strings across sources never link by themselves (`crates/aegis-server/src/identity.rs`).
4. **Atomic audit retention and verification (222):** trimming deletes bounded batches and advances the anchor in one transaction; verification reads anchor and rows in one snapshot (`crates/aegis-server/tests/postgres.rs`).
5. **Immutable methodology pins (223, ADR 0074):** projects persist a pack digest and load the pack by that digest; legacy unpinned files stay explicitly unpinned (`crates/aegis-model/tests/methodology_pins.rs`).
6. **Engine and protocol compatibility (224, ADR 0075):** calculation semantics, wire protocol, file format and pack digest are versioned separately (`crates/aegis-model/src/compat.rs`); the server rejects incompatible writes and an incompatible client stays read-only with a reason; baselines and report covers record engine, semantics and pack digest (`crates/aegis-client/tests/engine_compatibility.rs`).
7. **Release integrity:** the release workflow (`.github/workflows/release.yml`) builds the macOS and Windows apps, the server image, the SBOM and SHA-256 sums into a draft release; updates are signed manifests checked by `aegis-license` and never run by the app (ADR 0048). `scripts/release-check.sh` runs the machine-checkable lines of `docs/release-checklist.md`.

---

## 4. Not in 1.0

What is still open is in [`factory/backlog.md`](../factory/backlog.md). In short:

- **Code without a screen, not offered in 1.0:** the AI gateway and assistants, Jira and other server-side connectors, service tokens, composite projects.
- **Release 1.0 queue still open:** one real TARA done by a person in the app, and the owner's release steps (keys, signing, private vulnerability reporting).
- **After 1.0:** find in page, back and forward, and smaller screen gaps (255–259), then the AI evaluation work (248, 249).
