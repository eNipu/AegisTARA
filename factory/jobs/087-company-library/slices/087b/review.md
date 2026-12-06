VERDICT: PASS
## For the owner
What changed: Four new authenticated RPCs (list, get, create draft, set state) on the `Aegis` service, with proto messages appended.
Drafts are visible only to the author (with current source-project read) and the source project's exact `methodology_owner`; approved and deprecated items are visible to any project reader.
Only Draft->Approved and Approved->Deprecated are allowed, and each requires the exact `methodology_owner` grant (via the new `Access::has_role`), with no Admin or development-bypass inheritance.
Look at: `crates/aegis-server/src/service/company_library.rs` `company_visible` and `company_owner` (the whole visibility and transition policy lives there); `company_create` (size caps run before deserialization, UUID issued server-side, author taken from the authenticated principal); `access.rs` `has_role` (relies on `roles_for` excluding Admin and dev bypass; the tests show this, but it is the main security assumption).
Risk: Low. The `lifecycle_*` tests ran against `MemoryStore` only, not PostgreSQL (see 087a note). They cover unauthenticated and denied callers, user/group/qualified-subject grants, Admin and dev without the exact role, hidden draft vs unknown UUID returning an identical message, revocation, stale and illegal transitions, consent, oversize and spoofed `uses`, and the catalog cap. Each fails if the matching policy line is removed.
View: git -C factory/worktrees/087-company-library diff 49a15206fd011bdaf49ef3c9d67c398fe19cd8f1..HEAD
## Findings
- none
## Lesson
none
NEXT: human
