GATE: PASS
Slice: 154a  Base: a5aedb8c656578c6efa0e1ef3baa20812d31d157


Diff: 562 counted lines, 16 files
ok   scripts/ci.sh crates/aegis-model crates/aegis-proto crates/aegis-server crates/aegis-client
ok   cargo test --locked -p aegis-model --test review_targets
ok   cargo test --locked -p aegis-server --test review_rpc
ok   cargo test --locked -p aegis-server --test license an_expired_license_refuses_review_notes_but_still_lists_them
ok   cargo test --locked -p aegis-server --test postgres review_notes_are_kept_and_tampering_shows
