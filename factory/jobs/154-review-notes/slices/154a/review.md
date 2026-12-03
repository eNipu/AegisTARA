VERDICT: PASS
## For the owner
What changed: review reads can now report, per noted target, the latest accepted op sequence that touched it (`change_through_seq` + `target_last_changed` on `ListReviewEntriesResponse`, opt-in via `include_change_status`), plus a `can_add` capability hint; a new `ProjectStore::visit_review_ops` streams a gap-checked `(after, through]` op range on all three stores.
Look at: crates/aegis-server/src/service.rs:133-215 (`review_changes` suffix scan, canonical keys, tree-removal folded into node targets, horizon omitted on corrupt/unavailable) — the core correctness; crates/aegis-model/src/review.rs:117-258 (`Op::visit_review_targets` exhaustive owner mapping, tree/node/edge semantics); crates/aegis-server/src/store/postgres.rs:704-763 (keyset batches of 64, org check, hash-chain validation).
Risk: none — change metadata is omitted (not fabricated) when the op chain is corrupt or the methodology pack is unavailable, notes above the horizon stay unknown, and every new field defaults so existing callers are unaffected; all asserted sequence values (4..8, Some(6)/Some(9)) come from submit responses, so the tests fail if the computation is removed.
View: git -C factory/worktrees/154-review-notes diff a5aedb8c656578c6efa0e1ef3baa20812d31d157..HEAD
## Findings
- none
## Lesson
none
NEXT: human
