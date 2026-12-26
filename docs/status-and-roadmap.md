# AegisTARA — Status and Roadmap

- **Date:** 2026-12-24
- **Baseline:** `master`, release 1.0 candidate. The Slint app was removed on 2026-11-29 (D44, ADR 0077); it survives only on branch `slint-shell`.
- **Audience:** the next maintainer or agent picking up this repository.
- **Where the details are:** [current-architecture.md](current-architecture.md) (entry point), [architecture.md](architecture.md) (struct-level detail), [decisions.md](decisions.md) and [adr/](adr/) (why), [engineering-standards.md](engineering-standards.md) (binding rules), [`factory/backlog.md`](../factory/backlog.md) (every job, done and open, in priority order).

---

## 1. What release 1.0 is

A first release a customer can install and that we can support:

- **The desktop app** (`aegis-workbench`, GPUI) on macOS and Windows, working on a workspace folder on the computer (no server needed; without a license file it is the free Community edition, ADR 0079) or on projects on a company server.
- **Reports:** HTML, PDF, Word (DOCX) and Excel (XLSX) in English and Japanese, plus a CSV risk register and SVG attack trees.
- **The server image:** one customer-hosted server with PostgreSQL, password or company (OIDC) sign-in, an offline license, an event log and a hash-chained audit trail; also as an offline bundle for air-gapped sites.

Not in 1.0, although code exists: the AI assistants and gateway, Jira and other server-side connectors, service tokens, composite projects. No menu, setting or manual page offers them (job 243); the AI buttons appear only when an administrator has switched AI on at the server.

---

## 2. Status by area

| Area | State |
|---|---|
| Domain model and risk engine (`aegis-model`) | Built: arena attack trees, gates, explain-why, attack potential, risk matrix, controls and residual risk, conditions and assumptions, shared steps, goals and claims, lint, diff, methodology pins, compatibility contract |
| Methodologies | ISO/SAE 21434 + UN R155, EU CRA and STRIDE as data packs; the CRA and STRIDE packs at 0.2.0, the 0.1.0 packs still open old projects |
| Server (`aegis-server`) | Built and hardened (jobs 214–224): one actor per project, edit lease, submit reconciliation, PostgreSQL store, event log retention, qualified identities, production auth guard |
| Desktop app (`aegis-workbench`) | Built: start screen, project explorer with systems and templates, tables, inspector, attack-tree canvas with library, item definition (text, schematic, sketch), traceability matrix and graph, what-if, summary, versions, reviews, figures, Excel and document import, reports, penetration test findings as evidence (ADR 0080), app and project settings, administration, update check, legacy-folder conversion. GUI tests run on macOS and Windows on every push (239) |
| Reports | One document model feeds HTML, PDF (Inter + Noto Sans JP), DOCX and XLSX; report profiles pick sections, systems, filters, language and branding; exports are recorded in the event log |
| Languages | English and Japanese catalogs with a pseudo-locale check; the window, its errors and undo names, the reports and the workbooks are Japanese throughout, checked by tests (254, 241b, 241c, 266). No native speaker has reviewed the texts of 266 yet |
| Licensing and updates | Ed25519 license files with seats and grace period; without one, the free Community edition for noncommercial use, named on its reports; a team server always needs a license (ADR 0079); signed update manifests checked on request, the installer downloaded but never run (ADR 0048) |
| Release tooling | Release workflow on a `v*` tag (244), `scripts/release-check.sh` (246), SBOM per release, offline bundle |
| Security documents | `SECURITY.md` (five-year support period) and the product security pack in English and Japanese (`docs/security-pack/`, checked by `scripts/check-security-pack.sh`) |
| Website | `site/`, English and Japanese, with pictures made by `scripts/pictures.sh`; published to GitHub Pages by `pages.yml` once the owner turns it on |
| Test server | None runs today; `docs/railway.md` says how to set one up |

---

## 3. What is left before 1.0

The Release 1.0 queue at the top of [`factory/backlog.md`](../factory/backlog.md) is the source of truth. On 2026-12-24:

1. **Gate 1, nothing known is broken:** done; the last line, Japanese for the sentences the client library writes itself (266), is built.
2. **Gate 2, one real TARA start to finish:** the end-to-end release test is built (241) and the gaps it found are closed (241a to 241d). A person still has to do one real TARA in the app and note where it stops them.
3. **Gate 3, a release we can repeat and recover:** the dry run of the release workflow makes every file (244), and the upgrade, backup and restore test runs in CI (245).
4. **The owner's steps** (`scripts/release-check.sh` prints them): keep the two private keys offline (their public halves are in `vendor.keys` and `update.keys` since 2026-12-26), provide the signing certificates, turn on GitHub Pages, and publish the draft release. Private vulnerability reporting is on.

## 4. After 1.0

In backlog order: find in page, back and forward, and smaller screen gaps (255–259); a test plan for the penetration tester (268); for the AI suggestions, which 1.0 has as an option that is off by default, ideas rated by a security analyst, more settings, and a stored classification for each project before any cloud model is offered (271 to 273; the model and why it was chosen: [`ai-model-history.md`](ai-model-history.md)); then the Phase 6 and 7 lines further down the backlog. Company SSO for a specific provider, Polarion and JAMA connectors, and signed installers wait for a customer order or a certificate (`[waiting]` lines).

---

## 5. Quick start

**Build and verify (mirrors CI):**

```bash
scripts/ci.sh                  # fmt, clippy -D warnings, all tests, doc build
scripts/deny.sh                # license and advisory policy
tools/deny-fixtures/run.sh     # policy fixtures
scripts/release-check.sh --fast  # the release checklist lines a machine can check
```

The desktop app and its tests build on macOS and Windows only:

```bash
cargo run -p aegis-workbench            # opens the start screen
cargo run -p aegis-workbench -- <folder>  # opens a workspace folder
cargo test -p aegis-workbench
```

**A server for development:**

```bash
# In memory, development login, no license check (loopback only)
AEGIS_DEV_AUTH=1 AEGIS_DEV_LICENSE=1 cargo run -p aegis-server --features dev-auth,dev-license
# Password login, first admin from the variables
#   AEGIS_AUTH=password AEGIS_ADMIN_PASSWORD='choose a long one' AEGIS_DEV_LICENSE=1 cargo run -p aegis-server --features dev-license
# The same in containers with PostgreSQL
docker compose -f deploy/compose.test.yaml up --build
# Make keys and a license
cargo run -p aegis-license --features issuer -- keygen --key-id dev --out /tmp/dev.pk8
```

Production deployment: [deployment.md](deployment.md). Release steps: [release-checklist.md](release-checklist.md).

**Invariants that will bite you if broken:**

- **D10 — derived state is rebuildable.** Reference counts, evaluations and caches are never the source of truth; source state lives in `Project` arenas, `AttackTree` and `Methodology`.
- **Ops are validated and invertible.** Every change goes through `Project::validate` + `Project::apply`, which returns the inverse `Op`. Never change arenas directly.
- **R3 — cap before you allocate.** Every decode path enforces its limits before allocating.
- **R6 — no entity names in lint or error output.**
- **A4 — never materialize all attack paths.** Use the lazy `AttackPaths` iterator.
- **P4 — determinism.** Same ops in, same bytes out; iteration order comes from arenas and `BTreeMap`s, never `HashMap`s.
- **Wire format uses string keys, never indices.** Reordering a methodology pack must never change stored meaning.
- **Customers never see raw JSON, Markdown or git.** Files are storage only; every customer task has a screen.
