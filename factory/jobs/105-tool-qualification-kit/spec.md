## Title

Tool qualification evidence for AegisTARA

## Design Reference

- `docs/requirements.md:325` (NFR-08), `docs/decisions.md:85` (D8), and `docs/engineering-standards.md:27` (P4, P7 and section 2 performance budgets).
- Evidence sources are `crates/aegis-model/src/eval.rs`, `crates/aegis-model/tests/eval_properties.rs`, `crates/aegis-model/tests/explain.rs`, `crates/aegis-client/src/inspector.rs`, `crates/aegis-client/tests/inspector_view.rs`, `crates/aegis-model/benches/eval.rs`, `scripts/ci.sh`, `.github/workflows/ci.yml`, `factory/verify.py` and `.claude/agents/reviewer.md`.
- Deliverable is `docs/tool-qualification.md`.

## Problem & Goal

Customers working under ISO 26262 and ISO/SAE 21434 need reproducible evidence for their assessment of a specific AegisTARA release in their workflow. Under P7, reuse existing evidence in one document. Determinism checks help customers reproduce calculations, independent property checks help assess calculation correctness, and explain-why links a result to the inputs that drove it. Benchmarks help compare recompute times with internal targets, and gate and review records let customers trace checks to a change.

## Acceptance Criteria

1. The document identifies its intended users, evidence scope and limitations, and the customer's responsibility for deciding what their release and intended use require. It gives a release record checklist covering build version and source revision, input and methodology revisions, environment and toolchain, commands and results, and available CI and review records. Check the document with `test -s docs/tool-qualification.md` and review the checklist against the document.
2. The determinism and property sections distinguish repeat runs on original, cloned and rebuilt trees from independent recursive calculation of expected values and derivations. The document describes what is compared, the tested domains, and the scope of the evidence. Run `cargo test --locked -p aegis-model --test eval_properties`.
3. Explain-why includes a worked evaluator example with independently computed expected values and identifies what an Inspector cause shows. Run `cargo test --locked -p aegis-model --test explain explain_contents -- --exact` and `cargo test --locked -p aegis-client --test inspector_view primary_cause_resolves_threat_tree_gate_step_damage_and_condition -- --exact`.
4. The benchmark section gives the seeded fixture sizes, relevant recompute budgets and reference hardware, and instructions to retain measurements and compare them with targets. It distinguishes benchmark results from automated checks. Run `cargo bench --locked -p aegis-model --bench eval` and locate full and incremental evaluation rows.
5. The review section explains the factory gate, separate review and rework, the evidence to retain, and the scope of hosted CI. Compare the section against `factory/verify.py`, `.claude/agents/reviewer.md` and `.github/workflows/ci.yml`. Run `scripts/ci.sh`.

## Out of scope

Certification or compliance claims, standards interpretation or clause mappings, formal qualification decisions, historical results without source records, translations, and changes to code, tests, benchmarks, workflows or dependencies.

## Decisions

- Use one English Markdown document in `docs/` because NFR-08 asks for a single evidence document and the existing commands and records supply the evidence.
- Keep host-specific timings in the run record because customers need to tie measurements to the release, fixture and machine they assessed.
- Use one documentation slice, estimated at 180 Markdown lines with a 240-line planning target. The factory gate excludes documentation from its changed-line count.
