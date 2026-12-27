# Tool qualification evidence

This document collects the reproducible evidence for assessing a specific
AegisTARA release for use in workflows where the customer applies ISO 26262 or
ISO/SAE 21434. It does not certify, approve, or qualify the tool, and it maps
to no standard clauses. The evidence supports the customer's assessment; the
customer determines applicability, intended use, and any additional validation
their process requires.

Every claim below links to the repository evidence and names a command that
reproduces it from the repository root. The evidence covers the evaluation and
explain-why engine, its property tests, and the benchmarks behind the internal
performance targets. It does not cover the user interface beyond the explain-why
view model, the server, storage, or any hardware other than where a measurement
was actually taken.

## Contents

- [Determinism](#determinism)
- [Property tests](#property-tests)
- [Explain-why](#explain-why)
- [Benchmarks](#benchmarks)
- [Review workflow](#review-workflow)
- [Release evidence checklist](#release-evidence-checklist)

## Determinism

Engineering principle P4
([engineering-standards.md](../docs/engineering-standards.md)) requires that the
same input gives the same output, byte for byte. The evaluation engine is
checked against this policy by `check_deterministic` and
`check_all_deterministic` in
[eval_properties.rs](../crates/aegis-model/tests/eval_properties.rs).

The checks' actual scope, per randomly generated plan and per attribute domain
(`MaxMin<u8>`, `MinTime`, and the test-only `Poly`):

- Run the evaluation three times: on the generated tree, on a clone of it, and
  on a tree rebuilt independently from the same plan — same shape and child
  order, new node IDs (the check asserts the root IDs differ).
- Require all three runs to produce equal `Evaluation` values, equal `Debug`
  text (the byte-for-byte comparison), and the same recorded order of leaf
  calls.

This checks the evaluation engine over random DAGs with shared subtrees; it is
not an exhaustive proof, and it does not cover rendering, reports, or storage.
By default the small-plan property runs 256 cases and the large-plan property
32 cases per invocation; `PROPTEST_CASES` overrides the count for a longer soak
(`PROPTEST_CASES=10000 cargo test --release --test all eval_properties::`).

```sh
cargo test --locked -p aegis-model --test all eval_properties::
```

The explain-why trace is held to the same policy by `trace_deterministic_and_deep`
in [explain.rs](../crates/aegis-model/tests/explain.rs): two fresh evaluations,
one on a clone, must give equal derivations and equal `why_path` sequences for
every node.

## Property tests

The property tests in
[eval_properties.rs](../crates/aegis-model/tests/eval_properties.rs) compare the
engine against an independently written naive evaluator, not against itself.

`naive_node` traverses the graph by plain recursion with no memoization: a step
maps its raw plan value through the domain's leaf function and yields
`Derivation::Leaf`; a gate recurses into its children in stored order and hands
the collected values to the domain's `naive_gate` rule, which is written
separately from the production fold. Each recursive call consumes one unit of
the `NAIVE_BUDGET` work budget; a tree that exceeds it is skipped for that
domain (`prop_assume!`), not counted as a failure, and a coverage check keeps
the skipped share below 5% of small plans.

Three domains are used, chosen so that a wrong fold order or wrong gate rule
changes the result:

- `MaxMin<u8>`: leaves reduced to four levels, so ties are frequent; gates
  select the best child (maximum under OR, minimum under AND and sequential
  AND), with the earlier child winning a tie.
- `MinTime`: OR selects the minimum, AND the maximum, and sequential AND
  combines by summing in wide arithmetic (`Derivation::Combined`).
- `Poly`: a test-only domain where OR, AND, and sequential AND are three
  different non-commutative polynomial steps, so order and rule errors are
  visible in the value.

Two properties cover correctness, per case on every node:

- `random_dag_matches_naive`: the engine's values agree with the naive
  evaluator's values for all three domains.
- `random_dag_trace_matches_naive`: the engine's derivations also agree, so the
  explain-why trace (which child a selection took, when a gate combines) is
  independently computed, not merely repeated.

These are distinct kinds of evidence: the determinism checks above repeat runs
of the same implementation, while these properties compare against expected
values and derivations computed by independent rules.

A separate property, `random_dag_incremental_cache_matches_full_evaluate`,
checks that after sequences of single-step and multi-step rating edits the
cached incremental evaluation (`TreeEvalCache::recompute_steps`) agrees with a
fresh full evaluation on every node's value and derivation, for all three
domains.

```sh
cargo test --locked -p aegis-model --test all eval_properties::
```

Failures shrink to a small plan and are recorded in
`proptest-regressions/eval_properties.txt`, so a failing seed replays on later
runs.

## Explain-why

`Evaluation::explain`
([eval.rs](../crates/aegis-model/src/eval.rs)) exposes, for one node, an
`Explanation` with:

- `value()`: the node's value;
- `rule()`: the gate kind whose rule produced the value, `None` for a step;
- `derivation()`: how the value was produced (`Leaf`, `Selected` with the
  chosen child, or `Combined`);
- `inputs()`: the gate's children in stored order, each with its value;
- `decisive()`: the child whose value the gate took, `None` for a step or a
  combined gate.

Worked example with synthetic values, from the `explain_contents` test in
[explain.rs](../crates/aegis-model/tests/explain.rs) under `MaxMin<u8>`. The
fixture is a three-level tree: an OR root over an AND group with leaves 3, 1, 4
and a sequential AND group with leaves 5, 2, 6.

- The AND group's value is the minimum of 3, 1, 4, so 1; `decisive()` is the
  leaf with value 1.
- The sequential AND group's value is the minimum of 5, 2, 6, so 2; `decisive()`
  is the leaf with value 2.
- The OR root returns 2 and selects the sequential AND group: `rule()` is OR,
  `derivation()` is `Selected`, `inputs()` is `[(AND group, 1),
  (sequential AND group, 2)]`, and `decisive()` is the sequential AND group —
  the decisive child is present.

In the same fixture under `MinTime` (leaf values scaled by ten), the sequential
AND gate combines 50, 20, 60 into 130. Its `derivation()` is `Combined`, all
three inputs are listed, and `decisive()` is `None`: no single child decides a
combined gate.

The client turns these derivations into a navigable view model.
`explain_selection`
([inspector.rs](../crates/aegis-client/src/inspector.rs)) returns an
`InspectorExplain` with human-readable derivation `lines` and ordered
`causes`, each cause a `CauseTarget` with a role (for example "Deciding step",
"Capped by", "Excluded by"), a visual ID, a label, and the selection it opens;
the primary deciding cause comes first.

The client test
`primary_cause_resolves_threat_tree_gate_step_damage_and_condition` in
[inspector_view.rs](../crates/aegis-client/tests/inspector_view.rs) traces both
directions:

- For a threat whose feasibility comes from an attack tree, the primary cause is
  the deciding step of the OR root, and the threat's causes include its deciding
  damage scenario.
- For a step whose rating is capped by a security control, the explanation's
  first cause has role "Capped by" and targets that control.

This is view-model evidence: the same derivations the property tests check
against the naive oracle are what the explain-why view presents and navigates.

```sh
cargo test --locked -p aegis-model --test all explain::explain_contents -- --exact
cargo test --locked -p aegis-client --test all inspector_view::primary_cause_resolves_threat_tree_gate_step_damage_and_condition -- --exact
```

## Benchmarks

The recomputation budgets are requirements in
[engineering-standards.md](../docs/engineering-standards.md), measured on a
reference machine (a four-core laptop from 2022): full recompute from scratch
in at most 200 ms at 100,000 nodes and at most 3 s at 1,000,000 nodes; recompute
after one rating change in at most 5 ms at 100,000 nodes.

The `eval` benchmark target
([Cargo.toml](../crates/aegis-model/Cargo.toml),
[benches/eval.rs](../crates/aegis-model/benches/eval.rs)) measures these
workloads:

```sh
cargo bench --locked -p aegis-model --bench eval
```

- The fixture is built from a fixed seed, `0x5EED_0005`, with a deterministic
  generator, at sizes 100,000 and 1,000,000 nodes, so every run measures the
  same tree. The benchmark prints the fixture's node, edge, and link counts.
- `evaluate_max_min` is a full evaluation with `MaxMin<u8>`; compare its
  timings against the full-evaluation budgets at both sizes.
- `incremental_single_step` applies one step rating change through
  `TreeEvalCache::recompute_steps`; compare its timing at 100,000 nodes
  against the one-edit budget.
- `topological_order_only` measures `AttackTree::topological_order` alone, the
  first phase of `evaluate`. It is a diagnostic measurement to locate where
  time goes; it has no budget of its own.

These numbers are internal targets for our own development. They are checked by
comparing a benchmark invocation's output against the budgets by hand;
`scripts/ci.sh` runs formatting, linting, and tests only, and neither measures
benchmark timings nor enforces the timing budgets.

To retain the run context for comparison, record with the raw benchmark output:

- the raw timings per benchmark and size, and the printed fixture sizes;
- the hardware (CPU model, core count, memory), OS, and toolchain
  (`rustc -V`, `cargo -V`);
- the source revision the benchmark ran on.

Release-specific measurements belong in the assessment record for that release,
not in this document.

## Review workflow

Every change reaches the repository through a two-step local check and a hosted
check.

The factory gate ([verify.py](../factory/verify.py)) runs after the builder
commits. It diffs the slice commit against its base and checks every changed
path against the slice's allowed scope and size caps, then runs
`scripts/ci.sh` plus the slice's own checks and records the verdict, PASS or
FAIL, in the slice's `gate.md`. `scripts/ci.sh`
([ci.sh](../scripts/ci.sh)) runs `cargo fmt --check`, Clippy over all targets
with warnings as errors, and the test suite; it does not run benchmarks and
does not enforce timing budgets.

A separate reviewer then reads the slice's prompt, the commit diff, and the
build and gate records, judges each acceptance criterion against the evidence,
and records PASS or CHANGES with findings in the slice's `review.md`
([reviewer.md](../.claude/agents/reviewer.md)). Findings go back to the builder
for rework; a PASS is required before the change moves on.

The hosted check runs separately from the local factory workflow:
[ci.yml](../.github/workflows/ci.yml) runs `scripts/ci.sh` on every push to the
main branch, on release tags, and on pull requests, on a hosted Linux runner
with a PostgreSQL test database. Like the local check, it does not measure
benchmark timings.

## Release evidence checklist

For a release under assessment, record:

- Release and build identity, and the exact source revision (commit) assessed.
- The project/input revisions and methodology revision used with the tool.
- The intended use the customer assigns to the tool (customer's determination).
- Toolchain and environment: `rustc -V`, `cargo -V`, OS, and hardware.
- The commands run (tests and benchmarks above) and their results.
- Benchmark raw output compared against the internal targets, the measurement
  context from the Benchmarks section, and any discrepancies and their
  resolution.
- The available CI records for that revision (hosted workflow run) and, where
  the factory workflow was used, the slice `gate.md` and `review.md` records
  for the assessed changes.
