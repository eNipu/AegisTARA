# Release checklist

Run this list for every release build. Tick each line in the release notes.

`scripts/release-check.sh` runs every line a machine can check and prints the
rest as a short list for the owner. Run it from a clean checkout of the
release tag; every line must print `ok`. The Release workflow
(`.github/workflows/release.yml`) builds the files and a draft release on a
`v<version>` tag, where the version is the one in `[workspace.package]` of
`Cargo.toml` (`scripts/version.sh`).

## Licenses

- [ ] `scripts/deny.sh` passes (licenses, bans, advisories, sources).
- [ ] `tools/deny-fixtures/run.sh` passes (the rules still reject what they should).
- [ ] No Slint crate is in the build (`scripts/deny.sh` bans it, D44), so no
      Slint notice or badge is needed.

## License keys

- [ ] `crates/aegis-license/keys/vendor.keys` holds the production public key.
      An empty file means the build accepts no license
      and is always the Community edition (ADR 0079).
- [ ] The private key is offline and not in any repository or CI secret that
      builds pull requests.
- [ ] `crates/aegis-license/keys/update.keys` holds the production **update**
      public key. It is a different key from the license key.
- [ ] The address of the signed manifest is decided and given to customers
      (`update_url` in the app settings, or `AEGIS_UPDATE_URL`); air gapped
      customers leave it empty.
- [ ] The update private key is offline too, and held by fewer people than
      the license key.
- [ ] The server is built without the `dev-license` or `dev-auth` features
      (`cargo tree -p aegis-server -e features | grep -E 'dev-license|dev-auth'` prints nothing).
- [ ] The image is built with an empty `CARGO_FEATURES` build argument. The
      Railway test server sets it to `dev-license` (never `dev-auth`); a
      customer image enables neither. The CI job `server image`
      (`deploy/verify-image.sh`) builds it that way on every push and proves it
      refuses to start without a license and refuses all development-auth
      configuration aliases.
- [ ] `AEGIS_DEV_AUTH` and `AEGIS_DEV_LICENSE` are unset in the customer's
      environment.
- [ ] The customer's login method is agreed: company SSO (`AEGIS_AUTH=oidc`)
      or, for a trial only, password login (decision D10). A trial that moves
      to SSO runs `AEGIS_AUTH=both` and an admin turns password login off in
      the app (ADR 0039); check the app then shows only the company login.
- [ ] `aegis-license inspect` reads a license made with the production key
      against the shipped `vendor.keys`.

## Build

- [ ] Built from a clean checkout of a tag, with the pinned toolchain
      (`RUST_TOOLCHAIN` in `.github/workflows/ci.yml`; there is no
      `rust-toolchain.toml`, ADR 0007) and `--locked`.
- [ ] `cargo build --release --workspace --locked` uses the workspace release
      profile (LTO, one codegen unit, stripped).
- [ ] `scripts/ci.sh` passes with `AEGIS_TEST_DATABASE_URL` set, so the
      PostgreSQL tests run and are not skipped.
- [ ] `cargo bench -p aegis-canvas` shows no budget regression.
- [ ] Desktop workbench (`aegis-workbench`, GPUI, D44): built with
      `cargo build --release --locked -p aegis-workbench` (or
      `scripts/bundle-macos.sh` for the macOS `.app` bundle). Windows/RDP
      support remains gated on completing the Windows GPUI spike (`ADR 0066`).
- [ ] Hybrid post-quantum TLS (`AEGIS_TLS_PQ_POLICY`): verified with
      `crates/aegis-auth` PQ tests (`X25519MLKEM768` + Catalyst X.509).

## Server

- [ ] Migrations apply to an empty database and to the previous release's
      database, `VerifyAudit` returns a valid chain after the upgrade, and a
      `pg_dump` restored into an empty database reads back the same
      projects: `scripts/upgrade-restore-test.sh` (run by
      `scripts/release-check.sh`, previous release = the newest `v*` tag).
- [ ] The server starts only with TLS terminated in front of it, or on
      loopback (backlog 037 tracks TLS to PostgreSQL).
- [ ] `docker build -f deploy/Dockerfile .` succeeds from a clean checkout,
      the container runs as a non-root user, and a TCP probe of port 50051
      succeeds. (The image was not built when it was written.)
- [ ] `docker compose -f deploy/compose.yaml config` passes with a filled
      `deploy/.env`, and a fresh `up` creates the schema.

## Signing and publishing

- [ ] The update manifest is signed with the update key
      (`aegis-license sign-update`), and `aegis-license inspect-update` reads
      it back against `update.keys`.
- [ ] A test client on the previous release is offered this release, and a
      test client on this release is not offered it again. The installer
      passes `verify_download`.
- [ ] SHA-256 sums are published next to the artifacts.
- [ ] The tag's CI run has an `sbom-<tag>` artifact (job `SBOM`), and its
      three CycloneDX files are published next to the artifacts (NFR-05).
- [ ] The server image is built and tagged `aegistara-server:<release>`, and
      saved with `postgres:16` into `images.tar.gz`:
      `docker save aegistara-server:<release> postgres:16 | gzip -n > images.tar.gz`.
- [ ] `scripts/offline-bundle.sh` is run with the signed manifest
      (`update.aegis`), every installer, `images.tar.gz` and the update key
      (`--keys crates/aegis-license/keys/update.keys`), and its own
      `verify-bundle` step passes.
- [ ] The `aegistara-<release>-offline.tar` and its `.tar.sha256` are published
      to offline customers.
- [ ] The update public key PEM (`aegis-license public-pem --keys
      crates/aegis-license/keys/update.keys --key-id ID`) is given to each
      offline customer once, out of band, and its SHA-256 fingerprint is in the
      customer's contract papers.

## Cyber Resilience Act (NFR-05)

- [ ] The release notes state the end of the security support period
      (`SECURITY.md`: five years from release, or the next major version
      plus one year, whichever is later).
- [ ] Private vulnerability reporting is on for the repository
      (Settings → Code security), as `SECURITY.md` promises.
- [ ] Every vulnerability fixed in this release is listed in the release
      notes with its severity, and the reporter is credited.
- [ ] Any actively exploited vulnerability fixed here was reported to the
      CSIRT and ENISA within the CRA deadlines (24 hours, 72 hours,
      14 days after the fix).
- [ ] The release notes list the engine version (`ENGINE_VERSION`) and the
      oplog format version.

## Website

- [ ] `scripts/pictures.sh` was run on this release and its pictures committed,
      so the manual and the website show the released window.
- [ ] The website is on: Settings > Pages > Source "GitHub Actions", and the
      repository variable `PAGES` is `on` (`.github/workflows/pages.yml`).
- [ ] `site/index.html` and `site/ja/index.html` link the installers of this
      release instead of the build commands, and the prices match
      `COMMERCIAL.md`.

## Product security pack (NFR-07, NFR-09)

- [ ] `scripts/check-security-pack.sh --complete` passes.
- [ ] Every chapter of `docs/security-pack/` was re-read against this
      release, and each changed statement was changed in English and Japanese.
- [ ] The `Planned` rows that this release built were updated.
