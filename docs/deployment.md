# Deploying the server

This page is the short path from a license file to a running server. The
design is in `docs/adr/0034-release-scaffolding.md`.

## What you need

- A container runtime with Compose.
- The signed license file from the vendor (`aegis-license` makes it).
- A login method: an OIDC identity provider and a client for AegisTARA
  (`AEGIS_AUTH=oidc`), or password login for tests and trials
  (`AEGIS_AUTH=password` with `AEGIS_ADMIN_PASSWORD`, ADR 0035). To start
  with both and let an administrator turn the password form off later in
  the app (Administration, "Login"), use `AEGIS_AUTH=both` with the OIDC
  settings and `AEGIS_ADMIN_PASSWORD` (ADR 0039). If the company login
  ever breaks, start once with `AEGIS_PASSWORD_LOGIN=on` to get back in.
- To give a whole team access to a project, let the identity provider put
  the user's groups in the access token, as a list named `groups` or
  `roles`. In the app, add a project member, tick **Group** and type the
  name exactly as the token holds it (Microsoft Entra ID sends the group's
  object ID unless it is set to send names). A person taken out of the
  group loses the access when their current token ends.
- A TLS terminating proxy in front of the server. The server speaks plain
  HTTP/2 and HTTP/1.1 (gRPC-Web) and is bound to the host's loopback by
  default. Proxies that forward only HTTP/1.1 work with gRPC-Web
  (ADR 0036). `GET /healthz` is the health probe.

## Steps

```sh
cp deploy/.env.example deploy/.env       # fill in the passwords and OIDC values
cp /path/to/license.aegis deploy/license.aegis
docker compose -f deploy/compose.yaml --env-file deploy/.env up --build
```

The database is on an internal network that only the server can reach. The
server stops at start with a clear message if the license is missing, wrong,
or over its grace period.

## Offline install (air-gapped sites)

The offline bundle is one tar file, `aegistara-<release>-offline.tar`, with
its `aegistara-<release>-offline.tar.sha256`. Unpacking it gives one folder,
`aegistara-<release>-offline/`, with:

- `SHA256SUMS` and `SHA256SUMS.sig`: the file hashes and their signature.
- `update.aegis`: the signed update manifest.
- `installers/`: the desktop installers for each platform.
- `images.tar.gz`: the server images. Only bundles for server customers have it.

### Check it

Check the bundle on any machine before the files enter the site. The vendor
gives you the public key file `aegistara-update.pem` separately, with your
contract or read aloud by its fingerprint. Do not trust a key that came inside
the bundle. Checking the signature needs OpenSSL 3 or later (LibreSSL, the
default on macOS, cannot do it).

```sh
openssl pkeyutl -verify -pubin -inkey aegistara-update.pem -rawin -in SHA256SUMS -sigfile SHA256SUMS.sig
# prints: Signature Verified Successfully
sha256sum -c --strict SHA256SUMS      # macOS: shasum -a 256 -c --strict SHA256SUMS
```

### Server

```sh
docker load -i images.tar.gz
cp /path/to/license.aegis deploy/license.aegis
cp deploy/.env.example deploy/.env    # fill in as in Steps, then set:
# AEGIS_SERVER_IMAGE=aegistara-server:<release>
docker compose -f deploy/compose.yaml --env-file deploy/.env up -d --no-build
```

The compose file and `.env.example` come from the vendor with the bundle.

### Desktop

Install the file for your platform (macOS or Windows) from `installers/`.

### Updates

A new release comes as a new bundle. Check it the same way, then run
`docker load -i images.tar.gz`, change `AEGIS_SERVER_IMAGE` in `deploy/.env`,
and run `up -d --no-build`. Hand the new installers to users.

## Back up and restore

Everything users make (projects with their full change history, review
notes, baselines, figures, user accounts, memberships and the event log)
is in the PostgreSQL database `aegis`. Back it up with `pg_dump`; the server
can keep running, the dump is a consistent snapshot. In the folder that
holds `deploy/`:

```sh
docker compose -f deploy/compose.yaml --env-file deploy/.env exec -T postgres \
  pg_dump -U aegis -d aegis --format=custom > aegis-$(date +%Y%m%d).dump
```

Keep the dumps off the server host, for as long as your audit rules ask.
Keep a copy of these next to them; they are not in the database:

- `deploy/.env` and `deploy/license.aegis`.
- `AEGIS_STATE_DIR` and `AEGIS_SECRET_KEY`, if set (connectors, service
  accounts); the state files cannot be read without that key.
- `AEGIS_PACKS_DIR`, if set (extra methodology packs).

Restore into an **empty** database, for example on a new host after the
files above are back in place. A fresh `aegis-db` volume gives one:

```sh
docker compose -f deploy/compose.yaml --env-file deploy/.env up -d postgres
docker compose -f deploy/compose.yaml --env-file deploy/.env exec -T postgres \
  pg_restore -U aegis -d aegis --no-owner --exit-on-error < aegis-20270101.dump
docker compose -f deploy/compose.yaml --env-file deploy/.env up -d
```

To restore over a database that still exists, first stop everything with
`docker compose ... down` and remove the `aegis-db` volume
(`docker volume ls` shows its full name). That deletes the current data, so
check that the dump restores elsewhere before you do it. The user accounts
come back with the dump, so `AEGIS_ADMIN_PASSWORD` is not needed again.
After a restore, an administrator opens each project and runs "Check the
audit chain" in the project's settings; it must say the chain is intact.

## Upgrade the server

Back up first (above). Then load the new image (or `git pull` for a source
build) and start it as in Steps, with `up -d --build` or, from an offline
bundle, `up -d --no-build`. The server brings the database schema up to date
when it starts; the log names each migration it applies. A server never
starts on a database that a newer release has already migrated, so going
back to an older release means restoring the backup taken before the
upgrade.

`scripts/upgrade-restore-test.sh` runs this whole path before each release:
the previous release writes projects, this release upgrades the database,
`VerifyAudit` must pass, and a `pg_dump` restored into an empty database
must read back the same projects, history, review notes and baselines.

## Known limits of this build

- **Password login has no e-mail reset and no MFA.** Use it for tests and
  trials. Customers get company SSO (decision D10).
- **One server instance per database.** The account cache assumes it
  (ADR 0035).
- **`AEGIS_DB_TLS` is `off` by default**, for a database on the same host or
  a private network. `encrypt` and `verify` both encrypt the connection and
  check the database certificate and host name against the operating system
  trust store, or against `AEGIS_DB_CA_FILE` for a private certificate
  authority.

## Persistent admin state (connectors, service accounts, AI gateway)

Not part of release 1.0: connectors, service accounts and the AI gateway have
no screen in 1.0. Leave these two settings unset unless the vendor asks.

To preserve external connector credentials (Jira Cloud / Data Center), scoped
service-account token digests, and server-side AI gateway providers/policies
across server restarts, set both:

- `AEGIS_STATE_DIR`: directory path where the server writes atomic `0600` state
  files (`connectors.json`, `service_accounts.json`, `ai_gateway.json`).
- `AEGIS_SECRET_KEY`: 64-character hex string (256-bit master key) derived via
  HKDF-SHA-256 into domain-separated AES-256-GCM subkeys for connector
  credentials and AI provider API keys at rest. Generate one with
  `openssl rand -hex 32`.

The server refuses to start if `AEGIS_STATE_DIR` is set without
`AEGIS_SECRET_KEY`, and never writes plaintext API keys, Jira tokens, or
service-account bearer secrets to disk.

## Local AI assist model sidecar (optional, D12)

Not part of release 1.0: no screen in 1.0 uses the assist model.

To run an Apache-2.0 small model (e.g., Qwen3-1.7B or Qwen3-4B 4-bit GGUF)
locally with zero cloud egress, layer `deploy/compose.assist.yaml` on top of
`deploy/compose.yaml`:

```sh
docker compose -f deploy/compose.yaml -f deploy/compose.assist.yaml --env-file deploy/.env up --build
```

- `assist-model` (built from `deploy/Dockerfile.assist-model`, non-root user,
  read-only rootfs, `/health` healthcheck) joins **only** the `backend`
  network (`internal: true`) and publishes no host ports, enforcing
  `data_leaves_company = false` at the network boundary.
- Mount your Apache-2.0 GGUF weights read-only via `AEGIS_ASSIST_MODELS_DIR`
  (default `./models`, mounted at `/models:ro`); weights are never baked into
  the image or committed to git.
- Register the provider in `AiGateway` with `adapter = OpenAiCompatible`,
  `data_leaves_company = false`, `model_license = "Apache-2.0"`, and pass
  `aegis-golden` before enabling it on `Restricted` projects. See
  `tools/assist-model/README.md` for MLX QLoRA training and evaluation.

## Hybrid Post-Quantum TLS & Certificates (ADR 0077)

Every outgoing TLS connection (`aegis-client` and `aegis-server`) negotiates
**IETF `X25519MLKEM768` (`0x11EC`, NIST FIPS 203 ML-KEM-768 + X25519)** by
default and verifies **ITU-T X.509 Catalyst** post-quantum dual-signature
extensions (`SLH-DSA-SHA2-128f`, NIST FIPS 205) whenever present:

- `AEGIS_TLS_PQ_POLICY=hybrid_preferred` *(default)*: offers `X25519MLKEM768`
  first with classical fallback for legacy peers; verifies Catalyst PQ
  certificate extensions if present.
- `AEGIS_TLS_PQ_POLICY=hybrid_required`: enforces TLS 1.3 with
  `X25519MLKEM768` only (no classical KEX downgrade) and requires peer
  certificates to carry a verified Catalyst PQ dual signature or recognized
  PQ/composite algorithm OID.

Offline licenses and update manifests also support hybrid dual signatures
(`Ed25519 + SLH-DSA-SHA2-128f`) via `slh-dsa-sha2-128f:<key>` entries in
`vendor.keys` / `update.keys`. See [ADR 0077](adr/0077-hybrid-post-quantum-cryptography.md).

## Event log size

Every server keeps an event log (logins, exports, baselines, deleted
projects, admin actions), also with company login only (ADR 0046). An hourly
job removes events older than `AEGIS_EVENT_RETENTION_DAYS` (default 365) and
anything beyond `AEGIS_EVENT_MAX_ROWS` (default 1,000,000, oldest first). The
row cap stops a flood of failed logins from filling the disk. If an audit
rule needs longer keeping, raise the retention or copy the table out before
the job runs. A row is about 150 bytes, so the default cap is near 150 MB.

## Test server

No shared test server runs today. A test server on your own machine
(password login, no vendor license, PostgreSQL):

```sh
docker compose -f deploy/compose.test.yaml up --build
```

## Updates

The desktop app checks for updates only when a user sets an update address
in App settings, Updates, and asks (job 233, ADR 0048). It checks the signed
update manifest (`AEGIS-UPDATE-1...`, signed with a key that is different from
the license key), downloads the installer on request and never runs it. Without
an address the app makes no network call for updates: hand the new installers
to users, or ship them in the offline bundle (see "Offline install
(air-gapped sites)").
