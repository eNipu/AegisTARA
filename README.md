<div align="center">

# AegisTARA

**Automotive & Embedded Threat Analysis and Risk Assessment (TARA) Platform — Built End to End in Rust**

[![CI](https://github.com/eNipu/AegisTARA/actions/workflows/ci.yml/badge.svg)](https://github.com/eNipu/AegisTARA/actions/workflows/ci.yml)
[![Rust](https://img.shields.io/badge/Rust-2024%20%7C%20MSRV%201.99.1-orange.svg)](Cargo.toml)
[![Standards](https://img.shields.io/badge/ISO%2FSAE%2021434%20%7C%20UN%20R155%20%7C%20EU%20CRA-blue.svg)](docs/tool-qualification.md)
[![License](https://img.shields.io/badge/License-PolyForm%20Noncommercial%201.0.0-lightgrey.svg)](LICENSE)

*Native GPUI desktop workbench · Customer-hosted Rust gRPC server · Deterministic audit-ready risk engine · Air-gapped & enterprise ready*

[Quick Start](#-quick-start-run-the-beta) · [Capabilities](#-capabilities) · [Architecture](#-architecture) · [RustRover Setup](#-running-in-rustrover) · [Security Pack](docs/security-pack/README.md) · [Documentation](#-documentation)

</div>

---

## Why AegisTARA?

Most TARA workflows live in brittle spreadsheets or slow, cloud-only web forms where risk numbers cannot be reproduced, version history is lost, and confidential vehicle architectures leave the company network.

**AegisTARA** replaces spreadsheets with a single-codebase Rust platform engineered for automotive OEMs, Tier-1 suppliers, and embedded security teams:

- **Deterministic, Explainable Risk Engine** — Every attack feasibility score, impact rating, CAL, and risk value is computed deterministically from versioned methodology packs, with an interactive *explain-why* breakdown and a SHA-256 tamper-evident operation log.
- **Native Desktop Performance (GPUI)** — Hardware-accelerated attack-tree and interactive item-definition architecture diagrams on macOS and Windows, backed by instant local workspace folders or real-time hosted collaboration with edit leases.
- **Customer-Hosted & Air-Gap Ready** — Run on your own infrastructure (Docker Compose, PostgreSQL, Railway, or air-gapped offline bundles) with OIDC + PKCE + DPoP company SSO, signed offline licenses, and zero mandatory cloud telemetry.
- **Enterprise Integrations & Guardrailed AI (Off by Default)** — Native Jira Cloud / Data Center connectors, a scoped service-account Plugin API, ReqIF requirements exchange, and an optional server-side AI Gateway with strict data-egress rules, golden-set gating, and deterministic engine-number verification.

---

## Capabilities

| Area | What Ships in the Beta |
|---|---|
| **Standards & Methodologies** | Built-in **ISO/SAE 21434 + UN R155**, **EU CRA**, and **STRIDE** methodology packs; version-pinned per project and baseline. |
| **Visual Modeling** | Hardware-accelerated **Attack Tree canvas** (AND/OR gates, shared steps, reusable fragments, feasibility propagation) and **Interactive Architecture Diagram** (components, interfaces, data flows, trust boundaries, draggable layout). |
| **Traceability & Exchange** | Full requirement allocation, verification links, directed trace links, external issue references, and **ReqIF** import/export (verified against StrictDoc and third-party ReqIF fixtures). |
| **Reusable Libraries** | Built-in pattern library plus a governed **Company Library** (draft → approved → deprecated workflow with usage tracking). |
| **Executive Reports** | Single document model exporting **HTML, PDF, and XLSX** with selectable sections, branding, filters, per-export audit records, and full **English & Japanese** localization. |
| **Governance & Collaboration** | Role-based project access control, review threads with hash-chained review records, immutable versioned **Baselines**, and edit leases. |
| **Connectors & Plugin API** | Encrypted **Jira Cloud (v3) & Jira Data Center (v2)** push/link/status-sync connectors; **Public Plugin API** with scoped `aegis_sa_` service-account tokens (`read`, `propose`, `write`) and an example GitHub Issues bridge. |
| **Guardrailed AI Gateway** | **Off by default.** Admin-configured OpenAI-compatible & Anthropic providers with AES-256-GCM encrypted keys, classification-based egress policies, golden-set evaluation gate, Wave 1 drafting (damage, threats, rating rationale, engine-verified report summaries), and human-reviewed translation (`Provenance::ai`). |
| **Hybrid Post-Quantum Security** | Default **TLS 1.3 `X25519MLKEM768` (`0x11EC`, NIST FIPS 203)** hybrid key exchange, **ITU-T X.509 Catalyst** dual-signature certificate verification, **Ed25519 + FIPS 205 `SLH-DSA-SHA2-128f`** hybrid offline licenses/manifests, and HKDF-SHA-256 domain-separated AES-256-GCM encryption ([ADR 0077](docs/adr/0077-hybrid-post-quantum-cryptography.md)). |
| **Persistent Admin State** | Optional atomic `0600` encrypted state persistence (`AEGIS_STATE_DIR` + `AEGIS_SECRET_KEY`) for connectors, hashed service tokens, and AI gateway configuration across server restarts. |

---

## Architecture

```mermaid
flowchart LR
    subgraph Desktop["Desktop Client (macOS & Windows)"]
        WB["aegis-workbench<br/>(GPUI Native UI)"]
        CL["aegis-client<br/>(Sync, State, Reports, ReqIF)"]
        CV["aegis-canvas<br/>(Attack Trees & Diagrams)"]
        WB --> CL
        WB --> CV
    end

    subgraph Core["Shared Deterministic Core"]
        MD["aegis-model<br/>(Risk Engine, Ops, Baselines)"]
        PR["aegis-proto<br/>(gRPC / gRPC-Web API)"]
        AU["aegis-auth<br/>(OIDC, PKCE, DPoP, Keychain)"]
        LC["aegis-license<br/>(Signed Offline Licenses)"]
    end

    subgraph Server["Customer-Hosted Server"]
        SV["aegis-server<br/>(Actors, Leases, RBAC, Audit)"]
        DB[("PostgreSQL /<br/>Folder Store")]
        ST[("Encrypted Admin State<br/>(AES-256-GCM, 0600)")]
        AI["AI Gateway<br/>(Off by Default)"]
        JR["Jira Cloud / DC<br/>Connector"]
        SV --> DB
        SV --> ST
        SV --> AI
        SV --> JR
    end

    PL["External Plugins / CI<br/>(Scoped Service Tokens)"]

    CL <-->|"gRPC / gRPC-Web"| SV
    PL <-->|"Bearer aegis_sa_..."| SV
    CL --> MD
    SV --> MD
```

### Workspace Crates

| Crate | Responsibility |
|---|---|
| [`aegis-model`](crates/aegis-model) | Deterministic domain model, risk & feasibility engine, explain-why analysis, CBOR op log, snapshots, company library, ReqIF & report models |
| [`aegis-proto`](crates/aegis-proto) | Shared gRPC & gRPC-Web protocol definitions (`aegis.v1`) |
| [`aegis-server`](crates/aegis-server) | Multi-project actor server, edit leases, PostgreSQL & folder stores, RBAC, hash-chained audit log, license gate, Jira connectors, service accounts, AI gateway |
| [`aegis-auth`](crates/aegis-auth) | OIDC with PKCE, DPoP proof verification, OS keychain integration, shared `rustls` TLS configuration |
| [`aegis-canvas`](crates/aegis-canvas) | Attack tree & item-definition diagram layout, spatial hit testing (`rstar`), display list, SVG export |
| [`aegis-client`](crates/aegis-client) | Toolkit-agnostic client core: optimistic editing, undo/redo, sync, view models, HTML/PDF/XLSX reports, EN/JA i18n, typed connector & AI RPCs |
| [`aegis-workbench`](crates/aegis-workbench) | Native GPUI desktop application for macOS and Windows (standalone workspace folders + hosted server editing) |
| [`aegis-license`](crates/aegis-license) | Offline Ed25519-signed license files and update manifests |

---

## Quick Start: Run the Beta

### Prerequisites
- **Rust 1.99.1+** (`rustup` recommended; see `rust-version` in [Cargo.toml](Cargo.toml))
- **macOS or Windows** for the native GPUI desktop GUI (`aegis-workbench`); Linux/macOS/Windows for `aegis-server` and headless crates

### 1. Clean Release Build

```sh
cargo build --release --workspace --locked
```

Produces optimized binaries at `target/release/aegis-workbench` and `target/release/aegis-server`.

### 2. Run the Standalone Desktop GUI (No Server Required)

Launch directly into local workspace folders and built-in ISO/SAE 21434 sample TARA projects:

```sh
cargo run --release --package aegis-workbench --bin aegis-workbench
```

### 3. Run the Local Beta Server + Desktop GUI

Start `aegis-server` locally with password login and persistent encrypted admin state:

```sh
AEGIS_DEV_LICENSE=1 \
AEGIS_AUTH=password \
AEGIS_ADMIN_USERNAME=admin \
AEGIS_ADMIN_PASSWORD=aegis-admin-dev \
AEGIS_LISTEN=127.0.0.1:50051 \
AEGIS_SERVER_NAME="AegisTARA Local" \
AEGIS_STATE_DIR=.aegis-local-state \
AEGIS_SECRET_KEY=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef \
RUST_LOG=info \
cargo run --release --package aegis-server --bin aegis-server --features aegis-server/dev-license,aegis-auth/os-keychain
```

In a second terminal, launch the desktop GUI and connect to `http://127.0.0.1:50051` (`admin` / `aegis-admin-dev`):

```sh
RUST_LOG=info cargo run --release --package aegis-workbench --bin aegis-workbench
```

For production Docker Compose, TLS termination, OIDC+DPoP SSO, and air-gapped offline bundles, see [docs/deployment.md](docs/deployment.md).

---

## Running in RustRover

Open the repository root (`AegisTARA/`) in RustRover so it attaches the root `Cargo.toml` workspace (`crates/*`). Shared run configurations are pre-configured in `.idea/runConfigurations/`:

| Run Configuration | Purpose |
|---|---|
| **`1. Run Beta GUI (Release)`** | Builds and launches the optimized release build of `aegis-workbench`. |
| **`2. Run Server + GUI (Password Login)`** | Compound target: starts the local password-login server (`admin` / `aegis-admin-dev`) and opens the desktop GUI together. |
| **`3. Server (Password Login)`** | Starts `aegis-server` on `127.0.0.1:50051` with persistent encrypted state in `.aegis-local-state/`. |
| **`4. GUI (Desktop App)`** | Starts the dev build of `aegis-workbench` (default selected target); works standalone or connects to `http://127.0.0.1:50051`. |
| **`5. Server (Dev Auto-Login)`** | Starts `aegis-server` on loopback with development header auth (`aegis-server/dev-auth`, `AEGIS_AUTH=dev`). |
| **`7. Build Workspace`** | Builds all 8 crates (`build --workspace --features aegis-server/dev-license,aegis-auth/os-keychain`). |
| **`8. Test Workspace`** | Runs the full workspace test suite (`test --workspace`). |
| **`9. Smoke Test Server`** | Runs the `smoke` example client against `http://127.0.0.1:50051` to verify a running server. |

> **Note:** `aegis-workbench` already enables `os-keychain` via `aegis-client` — do not pass `--features aegis-auth/os-keychain` directly to `--package aegis-workbench`. Root `Cargo.toml` sets `[profile.dev.package."*"] opt-level = 2` so GPUI rendering stays smooth even in debug builds.

---

## Security, Compliance & Verification

Every change is gated by [`.github/workflows/ci.yml`](.github/workflows/ci.yml) and local quality scripts:

```sh
scripts/ci.sh                          # fmt, clippy (-D warnings), and tests across all 8 crates
scripts/ci.sh crates/aegis-server      # run CI on a single crate
scripts/deny.sh                        # cargo-deny license, advisory, ban, and source policy (D5)
scripts/deny.sh licenses bans sources  # offline dependency policy check
tools/deny-fixtures/run.sh             # policy negative-test suite
```

- **Strict Dependency Governance (D5):** Only 11 permissive open-source licenses are allowed by [`deny.toml`](deny.toml); every crate version is audited via `cargo-deny` 0.20.2.
- **Zero-Unsafe Core:** `aegis-model` and `aegis-server` enforce `#![forbid(unsafe_code)]`.
- **Fuzzing:** `crates/aegis-model/fuzz/` includes `cargo-fuzz` targets for `snapshot` (`Project::load`), `op_log` (`OpLogReader`), and `pack` (`Methodology::read_pack`).
- **Pre-push Hook:** Enable once per clone with `git config core.hooksPath .githooks`.
- **Buyer Security Pack (EN & JA):** Ready-to-share security architecture and questionnaire answers in [docs/security-pack/](docs/security-pack/README.md).

---

## Documentation

| Category | Documents |
|---|---|
| **Deployment & Operations** | [Deployment Guide](docs/deployment.md) · [Release Checklist](docs/release-checklist.md) · [Railway Test Server](docs/railway.md) |
| **Architecture & Decisions** | [Current Architecture](docs/current-architecture.md) · [Detailed Architecture](docs/architecture.md) · [Decisions Log](docs/decisions.md) · [ADRs (0001–0077)](docs/adr) |
| **Integrations & AI** | [Public Plugin API](docs/plugin-api.md) · [AI Backlog & Guardrails](docs/ai-backlog.md) · [Direction v1](docs/direction-v1.md) |
| **Compliance & Quality** | [Security Pack (EN/JA)](docs/security-pack/README.md) · [ISO/SAE 21434 Tool Qualification Kit](docs/tool-qualification.md) · [Engineering Standards](docs/engineering-standards.md) · [Status & Roadmap](docs/status-and-roadmap.md) |

---

## License

This repository is public for viewing, evaluation, and noncommercial use under the **[PolyForm Noncommercial License 1.0.0](LICENSE)** (`SPDX: PolyForm-Noncommercial-1.0.0`): anyone may read, study, modify, and share the code for any noncommercial purpose.

Any commercial use — selling AegisTARA, offering it as a hosted service, or shipping it inside a commercial product — requires a separate written commercial license from the author (open an issue or email **tokhandaker@outlook.com**). Commercial deployments are activated using signed offline license files (`crates/aegis-license`). See [docs/adr/0076-repository-license.md](docs/adr/0076-repository-license.md) for details.
