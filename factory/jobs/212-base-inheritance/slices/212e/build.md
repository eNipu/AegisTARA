# 212e build

Commit: 90ec35d Add the Base changed review of a system against a newer template version (212e)
Files:
- crates/aegis-client/src/base.rs (+262: ReviewKind, ReviewRow, BaseReview, base_review, review_ops, private review_parts/Matched/Reviewed)
- crates/aegis-client/src/commands.rs (+15: Edit::ApplyBaseReview and its to_ops arm)
- crates/aegis-client/tests/base_review.rs (new, 6 tests)

Done when:
1. `cargo test --locked -p aegis-client --test base_review`: 6 passed.
2. `cargo test --locked -p aegis-client --test base_status --test base_links`: 6 and 5 passed.
Before you commit: `cargo fmt --all` clean; `scripts/ci.sh crates/aegis-client`: all steps passed; `cargo check --locked --workspace` passes, so the workbench still builds.

Notes:
- `Removed` rows carry `old_base`, `new_base` and `local` as `None` and `field: None`. The label is the live name. The prompt did not say what these fields hold, and the GUI (212g) can read the name from `label`.
- A link is matched by (kind, part, part_of). If two parts have the same key, the first one in base order is used. Rows are sorted by the matched part's position, and links that match the same part stay in link order.
- `review_ops` computes all ops from the project as it was before the edit. Each target field is set at most once, and the link attributes come after the target edits. The new version is pinned last.
- If a removed part's link target is already gone, the link is left as it is (no row, no ops). This matches "links whose target is gone get no row".
- The refusal test checks the exact message "the review changed; open it again" (L09).
- A clippy type-complexity lint was fixed with a private type alias `Reviewed`.

NEXT: reviewer
