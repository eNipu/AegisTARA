GATE: PASS
Slice: 105a  Base: 20f0f7c187e320c2b955b92657f438e59c07550a


Diff: 0 counted lines, 1 files
ok   scripts/ci.sh
ok   test -s docs/tool-qualification.md
ok   cargo test --locked -p aegis-model --test eval_properties
ok   cargo test --locked -p aegis-model --test explain explain_contents -- --exact
ok   cargo test --locked -p aegis-client --test inspector_view primary_cause_resolves_threat_tree_gate_step_damage_and_condition -- --exact
ok   cargo bench --locked -p aegis-model --bench eval
