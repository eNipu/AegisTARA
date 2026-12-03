VERDICT: PASS
## For the owner
What changed: review notes now persist in `reviews/notes.json` beside the project — strict validated envelope, atomic private writes, and per-note SHA-256 fingerprints of the target's saved content computed in `Project::review_fingerprints`, so a note can report Unchanged/Changed/Unknown after project edits.
Look at: `crates/aegis-client/src/review_folder.rs` `validate()` (every untrusted field has a cap and a canonical check) and `append_review` (rechecks the on-disk record under the lock, writes the candidate, and only then publishes it); `crates/aegis-model/src/store/snapshot.rs` `review_fingerprint_rows` (fingerprint keys match `ReviewTarget`'s Display: `asset:<id>`, `tree_node:<tree>:<node>`, `project`, …, and provenance/visual_id are excluded so restoring authored content clears the indicator).
Risk: none found. Malformed, oversized, symlinked or nonregular storage is refused with the original bytes preserved (asserted in tests); failed appends keep the old file and the in-memory record; error strings are `&'static str` or cut paths, so no unbounded input reaches an error; no new dependency.
View: git -C factory/worktrees/154-review-notes diff b60a2b9e6de0f9aebd40dd040baf0be635c157e3..HEAD
## Findings
- none
## Lesson
none
NEXT: human
