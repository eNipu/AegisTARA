# AegisTARA Public Plugin API Guide (INT-07, D20, D36)

External plugins are separate programs in any language that talk to the
AegisTARA server over gRPC using the published schema in
`crates/aegis-proto/proto/aegis/v1/aegis.proto`. No native plugin code is
loaded into the server or desktop workbench (D20).

## Authentication: Scoped Service Account Tokens

1. An administrator issues a token via `CreateServiceToken` with:
   - `name`: human-readable service account label (e.g. `github-bridge`)
   - `scopes`: one or more of:
     - `read` — read project snapshots (`OpenProject`), status (`GetProjectStatus`), risks (`GetRisks`), and history (`ListHistory`)
     - `propose` — submit proposed edits onto a suggestion branch for human review (default for scripts and AI per D36)
     - `write` — acquire an edit lease (`AcquireLock`) and submit ops (`SubmitOps`) on allowed projects
     The scopes only narrow. The account also needs a role on each project: add
     the member `local:sa:<name>` with a role that covers the scope (`viewer`,
     `reviewer` or `analyst`). A token can never create a project, manage members
     or administer the server.
   - `allowed_project_ids`: optional list of project UUIDs (empty = all accessible projects)
   - `expires_ms`: optional Unix-epoch millisecond expiration timestamp
2. The server returns the `aegis_sa_...` secret token **once** and retains only
   its SHA-256 digest.
3. Pass the token in the `authorization` gRPC metadata header:
   `authorization: Bearer aegis_sa_<...>`
4. Administrators inspect active tokens via `ListServiceTokens` and revoke them
   immediately via `RevokeServiceToken`. Both creation and revocation are
   recorded in the server event log.

## Reading Projects and Submitting Links

- Call `OpenProject` to stream the `aegis-project v1` snapshot and read
  requirements (`ElementKind::Requirement`) and existing `ExternalRef` entries.
- To write back links (such as GitHub Issue URLs), acquire a lease with
  `AcquireLock`, encode `Op::SetExternalRefs` using `OpCodec`, and submit it
  with `SubmitOps` (requiring the `write` scope).

## Example Bridge: Mirroring Requirements to GitHub Issues

`crates/aegis-server/examples/github_issues_bridge.rs` demonstrates an external
bridge program backed by `aegis_server::github_bridge::mirror_requirements_to_github`:

```bash
AEGIS_PROJECT_SNAPSHOT=/path/to/snapshot.json \
GITHUB_OWNER=acme \
GITHUB_REPO=vehicle-security \
GITHUB_TOKEN=ghp_... \
cargo run --locked -p aegis-server --example github_issues_bridge
```

The bridge creates one GitHub issue per unlinked requirement, skips requirements
already linked to that repository, and prints the resulting `Op::SetExternalRefs`
records ready to submit through `SubmitOps`.
