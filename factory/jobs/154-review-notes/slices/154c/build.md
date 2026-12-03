Commit: pending (auto-committed by Taktfab harness) Connect saved review records to desktop project state (154c)
Files:
- crates/aegis-client/src/commands.rs
- crates/aegis-client/src/review.rs
- crates/aegis-client/src/session.rs
- crates/aegis-client/src/state.rs
- crates/aegis-client/tests/review_session.rs
- crates/aegis-workbench/src/app/files.rs
- crates/aegis-workbench/src/app/hosted.rs
- crates/aegis-workbench/src/app/mod.rs
- crates/aegis-workbench/src/app/review_state.rs
- crates/aegis-workbench/src/app/workbench.rs
- crates/aegis-workbench/tests/review_views.rs
Done when:
1. Hosted review actions are lease-free, refresh on acceptance, reject pending edits and isolate stale replies by project — `cargo test --locked -p aegis-client --test review_session` (deferred to Taktfab verify.py)
2. Opening and saving a copy preserve local notes, and corrupt local notes remain an explicit error — `cargo test --locked -p aegis-workbench --test review_views` (deferred to Taktfab verify.py)
Notes:
## Rework 1
- Fixed missing `epoch` local binding in `Actor::append_review` in `crates/aegis-client/src/session.rs` (`let (epoch, project_id) = (open.epoch, open.id.clone());`).
- Audited all modified files against 154c requirements (`ReviewSnapshot`, `Command::{LoadReviews,AddReview,AppendReview}`, `ProjectView` review fields, `session.rs` read coalescing / write serialization / epoch+generation guards, `app/review_state.rs`, `files.rs` open/save/Save As, `hosted.rs` mirror, and integration tests).
- Running under Taktfab's file-edit harness; `cargo fmt --all`, git commit, and `factory/verify.py` are executed automatically by Taktfab upon completion.

## Rework 2
- Completed the `QueuedCommand` channel wiring in `crates/aegis-client/src/session.rs` (`Session.commands`, `Actor.commands`, `Actor::run`, `Actor::on_command`, `Actor::append_review`) so queued review commands carry the displayed `(review_epoch, confirmed_seq)` and reject stale commands cleanly without polluting a newly opened project.
- Added `# Errors` / `#[must_use]` / field docs to `crates/aegis-client/src/review.rs` and `crates/aegis-workbench/src/app/review_state.rs`, checked `confirmed_seq` match on hosted `Workbench::append_review`, and cleared `hosted_reviews` in `Workbench::hosted_closed`.
- Running under Taktfab's file-edit harness; `cargo fmt --all`, git commit, and `factory/verify.py` are executed automatically by Taktfab upon completion.
NEXT: reviewer

## Rework (1.2)

154c uncommitted NEXT: reviewer
[59 tool calls]

## Rework (2.1)

154c uncommitted NEXT: planner

