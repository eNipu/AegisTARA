VERDICT: PASS
## For the owner
What changed: Traceability gets an "External references" mode: search any owner (all ElementRef kinds, 40-match cap applied after filtering), then add, edit, remove saved references.
Every change goes through `Workbench::apply_edit` (`Edit::SetExternalRefs`), so undo, read-only and hosted writes are the normal ones.
A draft keeps the owner's list as it was when the draft opened. Apply refuses if the owner is gone or the list changed since.
Look at: `external_refs_editor.rs` `build_next_refs` (about lines 60-110): it re-implements the model's URL, key and title checks by hand, so the two could drift apart (the model still validates on apply).
Look at: `external_refs_editor.rs` `apply_draft` and `remove_ref`: they rely on `apply_edit` for the read-only check and do not check `self.read_only` themselves.
Look at: `trace_targets.rs` `find_targets`: owner enumeration and `BaseLink` exclusion.
Risk: low. No URL opening or network access. Text caps and the http(s)-only URL rule are enforced before the edit and again by the model. Tests prove stale-baseline, deleted-owner, invalid-URL (`javascript:`), cancel, remove plus one undo, read-only rejection, and a match beyond the first 40 owners. Timestamp preservation is tested for an identical row (kept) and a changed title (cleared).
View: git -C factory/worktrees/076-external-refs-and-trace-links diff 788641a435150fe7130011f0b24366dd73ca30f9..HEAD
## Findings
- none blocking. The diff is 849 counted lines against a 570 soft target. The gate passed and it is under the 1200 hard ceiling.
## Lesson
none
NEXT: human
