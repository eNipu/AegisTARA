# AegisTARA

A learning project: a Threat Analysis and Risk Assessment (TARA) tool, written fully in Rust.

- A native desktop client talks to a server that each customer company hosts in its own cloud.
- Users log in with their company credentials.
- Automotive first (ISO/SAE 21434, UN R155). Other methodologies come later as data packs.
- Visual attack trees and interactive architecture diagrams with feasibility scoring, explain-why for every number, ReqIF exchange, company library, versions and baselines, and executive reports.
- Optional server-side AI gateway (off by default) with policy/egress controls, golden-set gating, deterministic engine number verification, and human-reviewed translation.
- External issue-tracker connectors (Jira Cloud / Data Center) and a public plugin API backed by scoped service-account tokens.

## License

This repository is public for viewing, evaluation, and noncommercial use under
the [PolyForm Noncommercial License 1.0.0](LICENSE) (SPDX:
`PolyForm-Noncommercial-1.0.0`): anyone may read, study, modify, and share the
code for any noncommercial purpose. Any commercial use — selling it, offering
it as a hosted service, or shipping it inside a commercial product — requires
a separate written commercial license from the author (open an issue or email
tokhandaker@outlook.com). The author, as copyright holder, is not bound by
this license and grants commercial rights case by case; the product's own
signed license files (`crates/aegis-license`) are that mechanism. Decision
record: [docs/adr/0076-repository-license.md](docs/adr/0076-repository-license.md).

## Status

The **beta** is built and tested end to end across all 8 workspace crates:
deterministic risk engine, server, password and OIDC+DPoP login, scoped service
account tokens, interactive attack-tree and architecture-diagram canvases,
ReqIF exchange, company library, Jira Cloud / Data Center connectors, server-side
AI gateway (Wave 1 drafting, deterministic engine-count verification, and
human-reviewed translation, off by default), persistent encrypted admin state,
offline licensing, baselines, reports (HTML, PDF, XLSX in English and Japanese),
and release scaffolding. The desktop app runs on GPUI (decision D44; some admin
screens are still CLI/RPC-only). A test server runs on Railway
([docs/railway.md](docs/railway.md)). Roadmap and open items:
[docs/status-and-roadmap.md](docs/status-and-roadmap.md).
Running the server: [docs/deployment.md](docs/deployment.md).

| Crate | Role |
|---|---|
| [`aegis-model`](crates/aegis-model) | Domain model, risk engine, analysis, persistence formats |
| [`aegis-proto`](crates/aegis-proto) | gRPC messages and service shared by client and server |
| [`aegis-server`](crates/aegis-server) | The server: actors, edit leases, PostgreSQL storage, audit, license gate |
| [`aegis-auth`](crates/aegis-auth) | Login: OIDC with PKCE, DPoP, keychain, shared TLS setup |
| [`aegis-canvas`](crates/aegis-canvas) | Attack tree layout, hit testing, display list, SVG |
| [`aegis-client`](crates/aegis-client) | Client core with no UI toolkit: editing, sync, view model, update checks |
| [`aegis-workbench`](crates/aegis-workbench) | The GPUI desktop app for macOS and Windows (standalone workspace folders, server sign-in and editing). The earlier Slint app is on branch `slint-shell`; what it did and this app does not yet do is listed in decision D44 |
| [`aegis-license`](crates/aegis-license) | License files and signed update manifests |

Start with [docs/current-architecture.md](docs/current-architecture.md) for the
post-hardening overview of the crates, runtime modes, authoritative state,
and recovery paths. Struct-level detail lives in
[docs/architecture.md](docs/architecture.md) (Part I: `aegis-model`, Part II:
the rest of the system).

## Running the Beta

### Build from source (clean release build)

```sh
cargo build --release --workspace --locked
```

### 1. Standalone Desktop GUI (no server required)

Opens the native GPUI workbench directly with local workspace folders and built-in sample TARA projects:

```sh
cargo run --release --package aegis-workbench --bin aegis-workbench
```

### 2. Local Beta Server + Desktop GUI

Start `aegis-server` locally with password login and persistent encrypted admin state (connectors, service account tokens, and AI gateway configuration):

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

In a second terminal, launch the GUI and sign in at `http://127.0.0.1:50051` with `admin` / `aegis-admin-dev`:

```sh
RUST_LOG=info cargo run --release --package aegis-workbench --bin aegis-workbench
```

To build and test the whole workspace in debug mode:

```sh
cargo build --workspace
cargo test --workspace
```

## Running in RustRover

Open the repository root (`AegisTARA/`) in RustRover so it attaches the root
`Cargo.toml` workspace (`crates/*`).

### One-click Run Configurations

Use the Run Configuration dropdown in the top-right toolbar and click the green
**Run** button:

| Run Configuration | Purpose |
|---|---|
| **`1. Run Beta GUI (Release)`** | Builds and launches the optimized release build of `aegis-workbench` (`run --release --package aegis-workbench --bin aegis-workbench`). |
| **`2. Run Server + GUI (Password Login)`** | Starts the local server with password authentication and opens the desktop GUI at the login screen. Log in with user **`admin`** and password **`aegis-admin-dev`**. |
| **`3. Server (Password Login)`** | Starts `aegis-server` alone on `127.0.0.1:50051` with password login (`admin` / `aegis-admin-dev`) and local state persisted in `.aegis-local-state/`. |
| **`4. GUI (Desktop App)`** | Starts the dev build of `aegis-workbench` (default selected configuration); works standalone or connects to `http://127.0.0.1:50051`. |
| **`5. Server (Dev Auto-Login)`** | Starts `aegis-server` alone on `127.0.0.1:50051` with loopback development auth (`--features aegis-server/dev-license,aegis-server/dev-auth,aegis-auth/os-keychain`, `AEGIS_AUTH=dev`). |
| **`7. Build Workspace`** | Builds all workspace targets (`build --workspace --features aegis-server/dev-license,aegis-auth/os-keychain`). |
| **`8. Test Workspace`** | Runs the full test suite (`test --workspace`). |
| **`9. Smoke Test Server`** | Runs the `smoke` example client against `http://127.0.0.1:50051` (`admin` / `aegis-admin-dev`) to verify a running password-login server. |

### Manual Setup / Reference

The shared run configurations are tracked in `.idea/runConfigurations/`. To
recreate or customize them manually in **Run → Edit Configurations…**
(`+` → **Cargo** / **Compound**) with working directory `$PROJECT_DIR$`:

1. **Server (`aegis-server`)**
   - **Command (Password Login):** `run --package aegis-server --bin aegis-server --features aegis-server/dev-license,aegis-auth/os-keychain`
   - **Command (Dev Auto-Login, loopback-only opt-in):** `run --package aegis-server --bin aegis-server --features aegis-server/dev-license,aegis-server/dev-auth,aegis-auth/os-keychain`
   - **Environment variables (Password Login):**
     `AEGIS_DEV_LICENSE=1`; `AEGIS_AUTH=password`; `AEGIS_ADMIN_USERNAME=admin`; `AEGIS_ADMIN_PASSWORD=aegis-admin-dev`; `AEGIS_LISTEN=127.0.0.1:50051`; `AEGIS_SERVER_NAME=AegisTARA Local`; `AEGIS_STATE_DIR=.aegis-local-state`; `AEGIS_SECRET_KEY=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef`; `RUST_LOG=info`
   - **Environment variables (Dev Auto-Login — rejected in normal builds without `dev-auth`):**
     `AEGIS_DEV_LICENSE=1`; `AEGIS_AUTH=dev`; `AEGIS_LISTEN=127.0.0.1:50051`; `AEGIS_SERVER_NAME=AegisTARA Dev`; `RUST_LOG=info`
2. **GUI (`aegis-workbench`)**
   - **Command (Dev):** `run --package aegis-workbench --bin aegis-workbench`
   - **Command (Release):** `run --release --package aegis-workbench --bin aegis-workbench`
   - **Environment variables:** `RUST_LOG=info`. Note: `aegis-workbench` already enables `os-keychain` via `aegis-client`; do not pass `--features aegis-auth/os-keychain` to `--package aegis-workbench`.
3. **Both at once (`Compound`)**
   - Add a **Compound** configuration containing the Server and matching GUI configurations so both launch with one click.

> **Tip:** The root `Cargo.toml` sets `[profile.dev.package."*"] opt-level = 2` (and `opt-level = 1` for workspace crates) so GPUI rendering, path rasterizing, and font shaping run smoothly even in debug/dev runs. For maximum responsiveness and beta testing, use **`1. Run Beta GUI (Release)`**.

## Documents

1. [docs/decisions.md](docs/decisions.md): decisions made so far. Start here.
2. [docs/direction-v1.md](docs/direction-v1.md): desktop client, customer-hosted server, login, v1 scope.
3. [docs/ai-backlog.md](docs/ai-backlog.md): how AI features fit, and in which order.
4. [docs/engineering-standards.md](docs/engineering-standards.md): coding requirements for performance, data structures, algorithms, and learning.
5. [docs/current-architecture.md](docs/current-architecture.md): post-hardening architecture overview (all nine crates, modes, recovery, security/identity/compatibility boundaries).
6. [docs/status-and-roadmap.md](docs/status-and-roadmap.md): historical delivery log and handoff roadmap.
7. [docs/architecture.md](docs/architecture.md): struct-level architecture reference.
8. [spikes/gpui-shell/RESULTS.md](spikes/gpui-shell/RESULTS.md) and [spikes/RESULTS.md](spikes/RESULTS.md): UI toolkit spikes (Slint for v1; GPUI chosen for the workbench replacement in ADR 0066).
9. [docs/brainstorm.md](docs/brainstorm.md): the full first brainstorm.
10. [docs/deployment.md](docs/deployment.md) and [docs/release-checklist.md](docs/release-checklist.md): running and shipping the server.
11. [docs/adr/](docs/adr): decision records `0001` through `0075` (covering the model, workspace, server, auth, canvas, client, shell, licensing, reports, GPUI workbench, origin isolation, qualified identities, methodology pins, and engine compatibility).
12. [docs/review-requirements.md](docs/review-requirements.md): what to review before the work is accepted.
13. [docs/railway.md](docs/railway.md): the test server on Railway.
14. [docs/security-pack/](docs/security-pack/README.md): the product security pack, in English and Japanese, for a buyer's security team and for answering vendor questionnaires.
15. [docs/plugin-api.md](docs/plugin-api.md): public plugin API, scoped service-account tokens, and the example GitHub Issues bridge.
16. [docs/tool-qualification.md](docs/tool-qualification.md): ISO/SAE 21434 tool qualification evidence kit.

## Continuous integration

Every push and pull request runs [`.github/workflows/ci.yml`](.github/workflows/ci.yml)
on each production crate (`crates/*`, one Cargo workspace, ADR 0025): `cargo fmt --check`,
`cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`,
the `cargo-deny` policy below, and `cargo check --locked` at the minimum
supported Rust version (1.99.1). Rationale: [docs/adr/0007-workspace-ci.md](docs/adr/0007-workspace-ci.md).

Run the same gates locally before you push. Pull requests on GitHub only
run `cargo-deny`; the other jobs run once a change lands on `master`. The
pre-push hook runs `scripts/ci.sh` for you (skip once with
`git push --no-verify`); enable it once per clone:

```sh
git config core.hooksPath .githooks
```

The commands:

```sh
scripts/ci.sh                    # fmt, clippy, test for the whole workspace
scripts/ci.sh crates/aegis-model # one crate
scripts/deny.sh                  # cargo-deny (see below)
tools/deny-fixtures/run.sh       # deny.toml policy fixtures
```

`scripts/ci.sh` prints one `ok` or `FAIL` line per step, shows the
output of failing steps only, and exits 1 if any step failed. CI pins one
Rust version (`RUST_TOOLCHAIN` in `ci.yml`); a newer local compiler may
report lints CI does not see yet.

## Dependency licenses

Production crates (`crates/*`) must pass the `cargo-deny` policy in
[`deny.toml`](deny.toml) (decision D5, standard Q7): licenses, advisories,
bans, and sources. Rationale: [docs/adr/0003-cargo-deny-policy.md](docs/adr/0003-cargo-deny-policy.md).

Install the pinned version (cargo-deny 0.20.2):

```sh
cargo install cargo-deny --version 0.20.2 --locked
```

Run it from the repo root:

```sh
scripts/deny.sh                          # all checks, every crate (fetches the advisory database)
scripts/deny.sh licenses bans sources    # offline
tools/deny-fixtures/run.sh               # proves the policy rejects what D5 forbids

# one crate by hand (cargo-deny 0.20: --config goes before `check`)
cargo deny --manifest-path crates/aegis-model/Cargo.toml --config deny.toml check
```

Only the 11 licenses allowed by D5 pass. To accept a "review first" license
(for example MPL-2.0), first record the approval as a decision in
`docs/decisions.md`, then add one exception per crate and version to
`[licenses] exceptions` in `deny.toml`, with a comment naming that decision:

```toml
exceptions = [
    # Approved in D<N>: <reason>.
    { crate = "name@1.2.3", allow = ["MPL-2.0"] },
]
```

Never widen `allow` for a review-first license, and never add a `deny` list.

Non-shipped tooling (dev-dependencies and fuzz crates) may also use NCSA
(D5), again only through a per-crate exception, plus a `[bans] deny` entry
with `wrappers` that keeps the crate out of everything that ships.
`scripts/deny.sh` also checks each `crates/*/fuzz/Cargo.toml`.

## Fuzzing

`crates/aegis-model/fuzz/` is a `cargo-fuzz` crate (not a production crate,
not in CI) with three targets: `snapshot` (`Project::load`), `op_log`
(`OpLogReader`), and `pack` (`Methodology::read_pack`). Seeds are the golden
v1 files and the two methodology packs in `seeds/`. Rationale:
[docs/adr/0009-save-load-format.md](docs/adr/0009-save-load-format.md) and
[docs/adr/0011-methodology-pack-files.md](docs/adr/0011-methodology-pack-files.md).

```sh
crates/aegis-model/fuzz/run.sh                # all three targets, 60 s each, stable toolchain
crates/aegis-model/fuzz/run.sh 600 op_log     # one target, 10 minutes

# or, with a nightly toolchain and cargo-fuzz (adds AddressSanitizer)
cd crates/aegis-model/fuzz
cargo +nightly fuzz run snapshot corpus/snapshot seeds/snapshot -- -max_total_time=60
```

A crash is saved under `artifacts/<target>/`; replay it by passing that file
to the target binary (or `cargo fuzz run <target> <file>`).
