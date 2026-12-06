VERDICT: PASS
## For the owner
What changed: The hosted client session can now list, load, draft, approve and deprecate company library entries, and insert an approved, filled copy as an ordinary saved edit.
Each insert carries its company item ID in the pending batch, so the server counts one use when the batch is committed. Undo and redo do not count again.
A "save this tree" offer appears only after the server confirms a library insert or a bulk edit of 5 or more changed items on the selected tree. It clears on project change and on resync.
Look at:
- crates/aegis-client/src/session.rs:3427-3457 — decides which edits get an offer (insert target tree, or the selected tree on the Trees page for a pruned bulk edit with 5 or more items). 3379-3384 then keeps the offer only if the generated ops touch that tree.
- crates/aegis-client/src/workspace.rs:574-609, 622-652 — batching stops before the 33rd counted insert, a retry rebuilds the same item ID list, and accept returns the offer tree and whether a use was counted.
- crates/aegis-client/src/session/company_library.rs:126-152 — the write lock clears before the epoch check, so a late reply from an old project cannot lock writes forever. List and item replies are dropped by generation.
Risk: Low. The hosted-session test runs a real server (MemoryStore). It covers: a refused draft without the sharing confirmation, draft then approve, item load, an insert blocked in read-only mode, an insert refused for missing slots, an optimistic copy with no offer while the submit is paused, then the offer after confirmation, use count 1, undo and redo keeping the same offer, a pruned 4-item bulk edit with no new offer, a 5-item bulk edit with a higher token, deprecation during an in-flight insert (rejected, no tree, offer unchanged, uses still 1), and the view reset on a new project. Not exercised by any test: the 32-use coalescing cap, and clearing the offer on resync (the code is at session.rs:1997). The offer token is `self.revision + 1`. It always increases, but two confirmations handled before one publish could repeat a token. That is unlikely and harmless, because the tree is in the offer too. `company_writing` is shared by all projects in the session, so for a short time after a project switch the new project shows "writing" until the old reply arrives. The slice build.md holds only a placeholder (diff stat, "NEXT: planner") rather than the requested commit, Done-when and Notes. The gate shows both required commands passing, and the diff completes every step, so I treated it as a reporting gap, not a blocker.
View: git -C factory/worktrees/087-company-library diff d2aa3745c21eda9b6af19c78d67a048f78f01969..HEAD
## Findings
- none blocking.
## Lesson
[reviewer] When a slice adds a cap or a reset path (here the 32-use coalescing cap and the resync offer clear), check that a test reaches it. A whole-flow session test can pass while never hitting the boundary.
NEXT: human
