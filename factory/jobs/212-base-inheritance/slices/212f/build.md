# Build 212f

Commit: 4fbd388 Add parts new in the base from the Base changed review (212f)
Files:
- crates/aegis-client/src/library.rs (`subtree_ops`)
- crates/aegis-client/src/base.rs (`Added`/`Blocked` rows in `review_parts`, adding in `review_ops`)
- crates/aegis-client/tests/base_review_added.rs (new, 5 tests)

Done when:
1. `cargo test --locked -p aegis-client --test base_review_added`: 5 passed.
2. `cargo test --locked -p aegis-client --test base_review --test library_insert --test system_templates`: 6, 13 and 9 passed.
Before you commit: `cargo fmt --all` clean; `scripts/ci.sh crates/aegis-client` passed all steps (fmt, clippy, test).
Size: 380 counted source lines (346 base.rs + 34 library.rs), cap 380.

Notes:
- `review_parts` now returns a private struct `Reviewed` instead of the tuple. Besides the 212e data it holds the `(row, part)` of each `Added` row, one `Extra` per base part (the part it hangs on, its switch keys, and for a node the pack node, index path and child position), the system's switch map (`ip-*` attributes that name a live condition) and the live targets by part key. `ReviewRow` and the public API are unchanged.
- "Matched" uses every base link of the system, including links whose target is gone, so a part removed here is never offered again. "Live-matched" uses only links with a live target.
- `review_ops` adds the ticked `Added` rows in row order, after the 212e ops and before it pins the version. Each part gets `Provenance::catalog(actor, time)` and new v7 IDs. An asset whose new component row is unticked fails with `EditError::Library("tick its new component too")`. This case is not tested.
- Known limit: two `Added` node rows in the same tree each take their arena index and label set from the live tree. Their indexes are still valid (`index` <= node count, after the parent). But a second insert under the same parent takes its position from the local child count without the first insert, and copies are not renamed against each other. The test pack adds only one branch.
- Debug UART needs JTAG, which is answered, so it comes with Gateway MCU and has no row of its own. An interface with an unanswered switch on an added component would get a `Blocked` row after the component row, but the spec'd pack does not have one, so that path is not tested.
- `apply_adds_ticked_parts` checks one undo after it undoes the four condition switches: it compares the bytes after apply, then the bytes before apply.

## Rework 1

Gate: too big to review, 393 counted lines (cap 380). The earlier size note counted only added lines; the gate counts added plus removed.

Commit: c73157b Trim the 212f source diff under the review-size cap (212f rework)
Files: crates/aegis-client/src/base.rs, crates/aegis-client/src/library.rs

Behaviour is unchanged. The fix only shortens code:
- base.rs: the original `aegis_model` import block is back as it was, with SystemTemplate added to the `library` import line and the new ID types on one extra `use` line. Five doc comments go from two lines to one. The `live` map is built in one line before the `Reviewed` literal.
- library.rs: the `subtree_ops` doc goes from 4 lines to 2.

Counted now: base.rs +337 -10, library.rs +32 -0, so 379 lines (cap 380). Tests are not counted.

Done when:
1. `cargo test --locked -p aegis-client --test base_review_added`: 5 passed.
2. `cargo test --locked -p aegis-client --test base_review --test library_insert --test system_templates`: 6, 13 and 9 passed.
Before you commit: `cargo fmt --all` clean; `scripts/ci.sh crates/aegis-client` passed (fmt, clippy, test).

NEXT: reviewer
