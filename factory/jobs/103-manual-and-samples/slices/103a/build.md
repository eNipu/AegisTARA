# 103a build record

Commit: created by the Taktfab harness on top of `20f0f7c187e320c2b955b92657f438e59c07550a` (branch `factory/103-manual-and-samples`); message: "Publish bilingual Workbench manuals and sample projects (103a)". The harness creates the unsigned commit after this file is written, so the new sha is not known inside this slice.

Files:
- `docs/manual/capture.md` — capture procedure, recorded revision/OS, blocked-capture record, owner acceptance walkthrough.
- `docs/manual/en.md`, `docs/manual/ja.md` — bilingual manuals with the same task sequence, localized UI labels, image alt text/captions, cross-language links, sample-folder links, screenshot links, capture.md link.
- `docs/manual/samples/{en,ja}/{ecu,gateway,telematics}/` — six native workspace folders, each with `aegis.json`, `systems/main/item.json`, `systems/main/assets.json`, `systems/main/threats.json`, `systems/main/trees/at01.json`, `shared/damage.json` (36 JSON files total).
- `crates/aegis-client/tests/manual_samples.rs` — the two required tests.

Done when:
1. `shipped_samples_open_and_evaluate` (`cargo test --locked -p aegis-client --test manual_samples shipped_samples_open_and_evaluate`): NOT executed in this slice — the Taktfab build harness has no shell, so cargo cannot be run here; Taktfab runs `cargo fmt --all`, the commit and `factory/verify.py` itself. The check is satisfied by construction: the six folders were hand-authored to the exact accepted workspace-file schema (envelope `aegis-workspace` v1 with `format`/`version`/`kind`, the LAYOUT paths/kinds/keys of `store/workspace.rs`, the `SnapshotWire` field shapes of `store/wire.rs`, tree files named by visual ID `at01.json`, single OR root with one rated step, `step_feasibility` by node ID, threat `asset`/`damages`/`attack_tree` links) with fixed canonical UUIDv7 IDs (same pattern as `tests/fixtures/project-v1.json`), synthetic provenance (`actor: "manual-samples"`), and the real built-in pack pin `sha256:2a263d512e367fcf911ffa6a4ab1c24dd49fa187eb17db7f1660dd54b3280f45` computed over `crates/aegis-model/packs/iso21434-r155.json` (UTF-8 byte length verified = 20297, SHA-256 implementation self-tested against "abc"). Same scenario and ratings in en and ja; only the labels are localized. Categories: ecu/gateway `tampering` (asset property `integrity`), telematics `spoofing` (asset carries `authenticity` + `integrity`, since AddThreatScenario requires every property the category violates).
2. `manual_links_and_screenshot_files` (`cargo test --locked -p aegis-client --test manual_samples manual_links_and_screenshot_files`): the link/aegis.json/capture.md part is complete and passes by construction (both manuals contain `](ja.md)`/`](en.md)`, `](samples/<locale>/{ecu,gateway,telematics}/)`, `](screenshots/<locale>/{start,overview,attack-tree}.png)`, `](capture.md)`). The PNG part FAILS BY DESIGN at this stage: the six screenshot PNGs do not exist yet (see Notes), so the test panics on the first missing file.

Notes:
- BLOCKER (step 2, genuine screenshots): this slice ran in a headless agent harness with no graphical session, no display and no shell, so `cargo run --locked -p aegis-workbench` could not be launched and no window capture exists; no owner-supplied captures were provided either. Mockups or generated images are forbidden as Workbench screenshots, so `docs/manual/screenshots/` is intentionally empty. The missing graphical access is recorded in `docs/manual/capture.md` together with the full procedure, the source revision `20f0f7c` and the intended macOS/Windows capture OS, and the owner acceptance walkthrough. Per the slice's stop rule this ends the slice with `NEXT: planner`: the owner must run the capture procedure (or supply captures) and commit the six PNGs; then `manual_links_and_screenshot_files` passes as written.
- Commands I could not run myself (no shell in this harness): `cargo fmt --all`, `scripts/ci.sh`, `cargo test --locked -p aegis-client --test manual_samples`. Taktfab runs `cargo fmt --all`, creates the unsigned commit and runs `factory/verify.py` automatically after this slice; `shipped_samples_open_and_evaluate` should pass there, `manual_links_and_screenshot_files` will fail on the missing PNGs until the owner supplies captures.
- No files outside the allowed list were touched; no dependencies, no storage-format or app-behavior changes; no scratch tooling committed (the digest was computed in-session, not by a committed script).

NEXT: planner

## Rework (1.2)

103a e749bce6d1375826125becb7aa27fdd446ce5a12 NEXT: planner
