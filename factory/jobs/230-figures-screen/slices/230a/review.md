VERDICT: PASS
## For the owner
What changed: a new window-free module `aegis_client::figures` holds the rules for the coming Figures tab.
It checks a chosen picture file (empty, over 5 MB, not PNG/JPEG/SVG) before upload, works out which selected elements a figure may be attached to, and builds the table rows (caption, "Attached to", format, size).
All texts for the job are added in English, Japanese and pseudo, with a test that every one of them exists in all three.
Look at: crates/aegis-client/src/figures.rs:311-330 (`check_figure`: the quick file check; the server still does the full check, and the tests confirm the server accepts every file this accepts, including an SVG with a long leading comment);
crates/aegis-client/src/figures.rs:118-137 (`figure_target`: which selections can take a picture; written with no catch-all arm, so a new selection kind will not compile until someone decides it);
crates/aegis-client/src/figures.rs:261-271 (`size_text`: the size column in B, KB and MB, integer arithmetic only).
Risk: low. The file read is capped at 5 MB + 1 byte (`take`), so a huge file cannot fill memory. One small edge case: `size_text` multiplies the size reported by the server by 10. A debug build would panic, and a release build would show a wrong number, only if a server reported a size above about 1.8e18 bytes. The server limits figures to 5 MB, so a normal server cannot cause this. Nothing new is stored and no dependency was added.
View: git -C factory/worktrees/230-figures-screen diff 6777977f760648e2fcc8293f185e06dc40212982..HEAD
## Findings
- none blocking.
- Note (no change needed): the `read_figure` test makes a file of exactly MAX+1 bytes, so it would pass without the `take` cap too. The cap is visible in the code at figures.rs:342. A test that really proves the cap would need a much larger file, which is not worth it.
- Note: crates/aegis-client/src/figures.rs:268 `n * 10` could use `saturating_mul`, for the server-reported size case under Risk. This is optional hardening, not a defect.
## Lesson
none
NEXT: human
