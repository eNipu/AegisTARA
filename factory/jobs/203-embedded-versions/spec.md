## Title

203-embedded-versions: Versions timeline in the GPUI workbench: save version, baseline, compare, restore

## Design Reference

- `factory/backlog.md` line 49 (this job); `docs/design/workbench-breakdown.md` row `203-embedded-versions` (line 142): "A git library inside the app: save version, mark baseline, restore; license check; no git installation needed (D40). Done when: a machine with no git saves, tags, compares and restores with pinned calculation identities and no pending draft lost."
- `docs/decisions.md` D32 (git is the history in standalone mode: a commit is a change, a tag is a baseline), D40 (plain-word Versions timeline backed by a git library inside the app; the user never sees git), D42 (one methodology per workspace), D44 (versions, baselines, compare and history are missing from GPUI until 203), D5 (permissive licences only).
- `factory/jobs/207-gpui-spec/spec.md` S13 (Versions screen: timeline, semantic compare, baseline, restore) and section 2.1 (local saved means the folder save completed; hosted confirmed means the accepted server sequence).
- Mockup `docs/design/mockups/Versions3.dc.html`.
- Identities: `crates/aegis-model/src/compat.rs` (`ENGINE_SEMANTICS_VERSION`, ADR 0075), `Methodology::pack_digest` (223, ADR 0074), `crates/aegis-proto/proto/aegis/v1/aegis.proto` `BaselineInfo` fields 8-12.
- Existing code reused: `crates/aegis-client/src/folder.rs` (`WorkspaceFolder`), `crates/aegis-client/src/pages.rs` 3763-4090 (`Comparison`, `comparison`), `crates/aegis-client/src/session.rs` (`Command::LoadBaselines`, `CreateBaseline`, `CompareWith`, `LoadHistory`), `crates/aegis-workbench/src/app/figures_tab.rs` (tab pattern), `crates/aegis-workbench/src/app/files.rs` (save and replace).

## Problem & Goal

Since D44 the GPUI app has no versions: a consultant cannot freeze the TARA that was delivered, cannot show a customer or an assessor what changed since the last delivery, and cannot go back after a mistake. ISO/SAE 21434 work products must be traceable to the exact state, methodology and calculation engine that produced their risk numbers.

After this job the workbench has a Versions tab (command `show-versions`):

- Local folder: Save version (a named snapshot of the saved folder), Mark baseline (a named, unique label on a version), Compare (semantic changes between a version and the current state, kept up to date while editing) and Restore (the project goes back to a version; the state before is kept as a version first, so nothing is lost). History lives in an embedded git repository inside the project folder; no git installation is needed and the user never sees git.
- Server project: the same tab lists the server's baselines and its recent confirmed changes, creates a baseline and compares with one. Every row says where it comes from: "Saved on this computer" or "Confirmed by the server at change N".
- Every version and baseline shows the methodology (key, version, content digest) and engine (version, calculation semantics) that made it. Compare and restore are refused, with the reason on the row, when the methodology content differs or was not recorded; a different engine semantics version only adds a note, because numbers are always computed by this app's engine.

Business value of each moving part (P7): versions and baselines are the delivery record a consultancy hands over; compare is the change report customers and assessors ask for; restore removes the fear of breaking a project; the identity line is the evidence that the numbers are reproducible; the embedded library means nothing to install on locked-down customer laptops.

## Acceptance Criteria

1. `VersionStore` (`crates/aegis-client/src/versions.rs`) saves a project's workspace files as a version, lists versions newest first, marks a baseline, reads a version's files and project back, and refuses oversized, linked or nested-too-deep history entries without panicking — check: `cargo test --locked -p aegis-client --test versions`.
2. Saving files equal to the newest version creates no version — check: same command.
3. Each version records methodology key, version and digest and engine version and semantics; a version whose methodology differs or records none cannot be read as a project — check: same command.
4. The workspace folder still opens with a `.aegis-history` folder inside it — check: same command.
5. The git library passes the licence policy with no new exception and the store starts no process — check: `scripts/deny.sh licenses bans sources` and `! grep -q "std::process" crates/aegis-client/src/versions.rs` exits 0.
6. Timeline rows say "Saved on this computer" for local versions and "Confirmed by the server at change N" for server baselines, carry the identity text, and allow compare/restore only as rule 3 and the Decisions say; the session refuses to compare a baseline with another or no methodology identity — check: `cargo test --locked -p aegis-client --test timeline`.
7. Save version on a folder with an uncommitted cell draft saves the draft into the folder and the version; saving again with no change says so and adds nothing; Mark baseline labels the selected version and refuses a repeated name; the sample (no folder) and a read-only project are refused with a note — check: `cargo test --locked -p aegis-workbench --test versions_view`.
8. Compare lists an added asset as an "Added" line and drops it after undo; Restore brings back the version's project (checked against the folder reopened from disk), keeps a "Before restoring" version holding the replaced state, clears undo, and is refused (nothing written) for a version with other methodology content or a read-only project — check: same command.
9. On a server project the tab lists a created baseline as confirmed at the server's change number, lists confirmed changes, compares the baseline with the current state, and refuses Save version and Restore with a note — check: `cargo test --locked -p aegis-workbench --test versions_hosted`.
10. Every new message id exists exactly once in English, Japanese and the pseudo-locale, and the `show-versions` command has a label, icon and tooltip — check: `cargo test --locked -p aegis-client --test command_table --test timeline` and `cargo test --locked -p aegis-workbench --test versions_view --test versions_hosted every_new_message_is_translated`.
11. The whole workspace gate passes — check: `scripts/ci.sh`.

## Decisions

- History is a bare git repository in `<project folder>/.aegis-history` (D32, D40): hidden from the user, skipped by `WorkspaceFolder` (it skips names starting with `.`), readable with standard git tools by a developer, and it does not clash with a user's own `.git`.
- Library: `gix = "=0.91.0"`, `default-features = false`, `features = ["sha1"]`, MIT OR Apache-2.0; opened with `gix::open::Options::isolated()` so no user or system git configuration is read, no hook runs and no git executable is needed. The planner ran `cargo deny check licenses` on this exact feature set against `deny.toml`: it passes with no exception. This is the job's "license check".
- A version is a commit whose message is the name, a blank line and five trailers (`Aegis-Methodology-Key`, `Aegis-Methodology-Version`, `Aegis-Methodology-Digest`, `Aegis-Engine-Version`, `Aegis-Engine-Semantics`). A baseline is an annotated tag named `baseline-<ms>-<first 12 hex of the commit>` whose message is the baseline name; baseline names are unique in a folder. Reason: tag names have git character rules, user names do not.
- Save version first runs the normal Save, which commits open cell and rename drafts, so no pending draft is lost. Files identical to the newest version create no version (reason: no empty entries in the timeline).
- Restore order: read and identity-check the version, save the folder (open drafts included), save the current state as "Before restoring <name>", write the version into the folder, record "Restored <name>", then show it with no undo history (as opening a folder does). Reason: nothing is written before the checks pass, and every state stays restorable.
- Compare and restore are refused when the version's methodology key, version or digest differs from the open project's, or when the version records none: never guess a pack (223). A different engine semantics version only adds a note: the app always computes with its own engine and does not promise to run a historical one (224).
- A read-only local project (expired licence) refuses Save version, Mark baseline and Restore with the read-only reason; Compare stays available. On a server project Mark baseline is sent whatever the edit lock (the server needs no lease for it and answers itself).
- Server projects: Save version is not offered (the server keeps every confirmed change); Restore is not offered (the server has no restore call; a later job). Mark baseline sends the existing `CreateBaseline`, which the session already refuses while edits are pending.
- Save As into a new folder starts that folder's own empty history; the old folder keeps its history.
- The session's two compare refusals are plain English notices like every other session notice (no catalog ids); the rule itself is tested on rows in `tests/timeline.rs`, since the test server always records the identity.
- Two baselines on the same commit in the same millisecond collide on the tag name and the second fails with a history error; accepted (no counter suffix), nothing is lost or overwritten.
- Slice caps count only what `factory/verify.py` counts (line 26 `NOT_COUNTED`: tests, fixtures, `Cargo.lock`, docs are free); locales and `Cargo.toml` count.
- The comparison is recomputed after each edit from the version's project kept in the tab: O(change) per edit (standards section 2, diff budget), no git read per edit.
- The tab opens from the command palette (`show-versions`); no explorer node in this job.

## Out of scope

- Restoring a server baseline, and any server or proto change.
- An explorer node or process-map count for local versions.
- Comparing two old versions with each other (compare is always version vs current state).
- Undo back to an earlier edit of this session (UI-03 undo-to); the toolbar undo stays.
- Packing, pruning or garbage collection of `.aegis-history`; the `.aegis` bundle export of history.
- Importing old standalone folders' history and baselines (job 227).
