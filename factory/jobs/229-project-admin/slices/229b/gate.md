GATE: PASS
Slice: 229b  Base: 7ef22c361a75308e676278f245d74f4694cdf025


Diff: 103 counted lines, 12 files
ok   scripts/ci.sh
ok   cargo test --locked -p aegis-client --test sample_offer --test command_table --test palette
ok   cargo test --locked -p aegis-workbench --test server_sample
ok   cargo test --locked -p aegis-workbench --test command_wiring
ok   cargo test --locked -p aegis-workbench --test hosted_edit
