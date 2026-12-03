GATE: PASS
Slice: 148c  Base: 8433b986dbb165386521608a96e57056e282fa45


Diff: 103 counted lines, 15 files
ok   scripts/ci.sh
ok   cargo test --locked -p aegis-client --test misuse_navigation --test explorer --test palette --test command_table --test report_configuration
ok   cargo test --locked -p aegis-workbench --test misuse_cases_view
