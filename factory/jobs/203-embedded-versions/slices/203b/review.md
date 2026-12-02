VERDICT: PASS
## For the owner
What changed: Server baseline rows now carry the methodology and engine identity that the server already sends.
A new `timeline.rs` builds the Versions tab rows. Each row says where it comes from, which methodology and engine made it, and whether it can be compared or restored. The text is in English, Japanese and pseudo.
The session now refuses, with a warning, to compare a baseline that has no recorded methodology or was made with other methodology content. It used to show a misleading comparison.
Look at: crates/aegis-client/src/session.rs:3395-3417 (the refusal gate before the download; a missing baseline row is now also refused, which the prompt asks for).
crates/aegis-client/src/timeline.rs:160-190 (`server_rows`: `can_restore` is always false, and rows are reversed to newest first).
crates/aegis-client/tests/session.rs:2451 (end-to-end proof that the real server fills the identity and that a matching baseline still compares).
Risk: Low. A wrong refusal would block every comparison. The new session test rules this out: it checks the digest against the server's own pack and the engine constant, then requires a comparison to appear. The refusal branch itself has no session test, because the test server always records identity. The prompt accepts this, and `tests/timeline.rs` covers the same rule (`identity_problem`) at row level. The server-supplied identity strings are shown as row text only. They do not go into paths, map keys or logs.
View: git -C factory/worktrees/203-embedded-versions diff 5234811e5a9fecb913c30f78c1090ed2b32d59ba..HEAD
## Findings
- None. Every "Done when" item is met, and the tests would fail if the change were removed:
  - The timeline tests check the exact status texts and the compare/restore flags for each identity case: match, other digest, missing, other engine.
  - The session test would time out if the `Internal::Baselines` fields were not filled, or if a matching baseline were refused.
  - `short_digest` uses `chars().take(19)`, so it cannot panic on a byte slice.
  - The code adds no dependency and changes no file outside the allowed list.
## Lesson
none
NEXT: human
