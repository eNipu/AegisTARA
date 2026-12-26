# `aegis-ai`: research kit for attack-tree models

**Nothing here runs in the product.** The app's step suggestions come from a small table
(`crates/aegis-client/src/suggest.rs`), and the server's AI features use a general language
model through the gateway (`tools/assist-model/README.md`). This kit is kept because its
data builder and its verifier are useful for the next attempt.

## What is in it

| Part | Files | State |
|---|---|---|
| Text form of attack trees and threats, both ways | `src/dsl.rs` | works, tested |
| Verifier: a candidate must be a valid tree of the methodology and pass the linter | `src/verifier.rs` | works, tested |
| Source trees: 18 written by us, 166 made by a script from MITRE EMB3D and CAPEC; Web/API set with `--domain web-api` | `src/corpus.rs`, `packs/`, `scripts/fetch_open_cyber_catalogs.py` | works |
| Data builder: cuts trees into training rows and splits them **by whole tree** | `src/dataset.rs`, `src/dpo.rs` | works, tested |
| Gear 1: a small linear model that predicts the next step | `scripts/train_gear1_scratch.py`, `src/predictor.rs` | measured, **not good enough** (below) |
| Gear 2: fine-tuning a 135M–500M language model on the tree text | `scripts/train_gear2_mlx.sh`, `scripts/prune_vocab.py` | frozen; it was never measured |

## Gear 1, measured on 2026-12-25

Rows of trees that were not in training (`scripts/eval_unseen_trees.py`). "Guess" always
gives the most common answers of the training rows.

| | Catalog trees: 559 rows of 38 trees | Trees written by people: 192 rows of 18 trees |
|---|---|---|
| Step label in the top 3 | 535 (95.7%), guess 142 (25.4%) | **33 (17.2%)**, guess 0 |
| Step label first | 488 (87.3%), guess 51 (9.1%) | 27 (14.1%), guess 0 |
| Feasibility first | 481 (86.0%), guess 262 (46.9%) | 117 (60.9%), guess 77 (40.1%) |
| Catalog reference first | 512 (91.6%), guess 201 (36.0%) | 63 (32.8%), guess 75 (39.1%) |

How to read it:

- The 95.7% is real but says little. The catalog trees come from one script and share one
  template, so an unseen one repeats what was learned. 93% of all rows are of this kind.
- On trees that people wrote, the model names the right step about one time in six, and its
  catalog reference is worse than a guess. A label counts only if it is the same text, so a
  good step in other words is counted as wrong; the ratings and references have no such excuse.
- Earlier versions of this file reported about 95% from a split by row: the rows of one tree
  were in training and in the test.
- The "100% verifier pass rate" of `aegis-ai eval` is measured after the verifier removed
  what it refuses. It says the filter works, not that the model is right.

**Decided (ADR 0081):** the model is not shipped, and the app no longer looks for a model
file. The next attempt needs trees written by people, for example accepted and edited
suggestions of customers who agreed to it, not more generated rows.

## Use

```sh
cargo test --manifest-path tools/aegis-ai/Cargo.toml
cargo run --release --manifest-path tools/aegis-ai/Cargo.toml -- generate --out-dir tools/aegis-ai/data
python3 tools/aegis-ai/scripts/eval_unseen_trees.py          # the table above
python3 tools/aegis-ai/scripts/train_gear1_scratch.py        # writes artifacts/gear1_model.json
cargo run --release --manifest-path tools/aegis-ai/Cargo.toml -- eval
```

`generate`, `stats` take `--domain embedded|web-api|all`. `verify-dsl <text>` checks one
candidate, `predict` shows what Gear 1 suggests for a context.

## Task history

The tasks as they were planned and closed. The accuracy figures in AI-06 and the pass rate in
AI-11 come from the split by row and from after the filter; the table at the top replaces them.

| ID | Task | Deliverable | Status |
|---|---|---|---|
| **AI-01** | **Compact TARA DSL & Parser** | `src/dsl.rs`: Token-efficient domain language (`<|meth|>`, `<|asset|>`, `<|gate:or|>`, `<|gate:seq_and|>`, `<|step|>`, `<|out_of_domain|>`) + bidirectional conversion to/from `aegis_model::library::ItemNode` and `AttackTree`. | **Done** |
| **AI-02** | **Deterministic `aegis-model` Verifier Gate** | `src/verifier.rs`: Compiler-in-the-loop gate that checks every candidate tree/threat against `AttackTree` DAG rules, `Methodology` vocabularies, `evaluate(MaxMin)`, and `Project::lint()`. | **Done** |
| **AI-03** | **English-First + MITRE EMB3D/CAPEC Corpus** | `src/corpus.rs`, `scripts/fetch_open_cyber_catalogs.py`, `packs/open_cyber_en.json`: Curated ISO/SAE 21434 + UN R155 trees plus 166 open-source MITRE EMB3D v2.0.1 and MITRE CAPEC STIX 2.1 scenarios (`ja` supported via `build_verified_with_options(true)`). | **Done** |
| **AI-04** | **Combinatorial Tree Masking & Split Exporter** | `src/dataset.rs`: Cuts complete trees at every gate, leaf, and sibling position (`3,222` SFT examples, `2,668` Gear-1 structural rows, `1,598` DPO pairs) and exports verified `train.jsonl`, `valid.jsonl`, and `test.jsonl`. | **Done** |
| **AI-05** | **Dataset & Verification CLI (`aegis-ai`)** | `src/main.rs`: CLI (`generate`, `stats`, `verify-dsl`, `predict`, `eval`) to build datasets, inspect distributions, run live ghost-node predictions, and benchmark accuracy. | **Done** |
| **AI-06** | **From-Scratch Gear 1 Structural Predictor** | `scripts/train_gear1_scratch.py`: Trains a template-aware multi-head sparse softmax model (`4.8 MB`) predicting `target_node_kind` (`91.9%` Top-1 / `100%` Top-3), `target_feasibility` (`95.8%` Top-1 / `100%` Top-3), `target_catalog` (`99.8%` Top-1 / `100%` Top-3), and `target_label` (`79.6%` Top-1 / `95.0%` Top-3). | **Done** |
| **AI-07** | **Tokenizer Vocabulary Surgery & Domain Pruner** | `scripts/prune_vocab.py`: Builds a pure cybersecurity/TARA vocabulary (`1,937` tokens, `29` special DSL tokens) from `vocab_corpus.txt`. | **Done** |
| **AI-08** | **Apple `MLX` SFT / QLoRA Pipeline (Gear 2)** | `scripts/train_gear2_mlx.sh`: One-command training script for `HuggingFaceTB/SmolLM2-135M/360M` or `Qwen/Qwen2.5-0.5B` (Apache-2.0) using Apple Silicon Metal (`mlx-lm`) on `mlx/train.jsonl`. | **Done** |
| **AI-09** | **Best-of-N Verifier-Guided Rejection Sampler** | `src/verifier.rs` (`verify_tree_dsl_strict`, `select_best_of_n`): Filters out any candidate that fails DSL syntax, vocabulary, `MaxMin`, `Project::lint()`, single-child gate rules, or duplicate-sibling checks. | **Done** |
| **AI-10** | **DPO Preference Pair Builder** | `src/dpo.rs`: Synthesizes `1,598` verified `(prompt, chosen, rejected, reject_reason)` pairs across 5 structural and ontology failure modes into `data/dpo/{train,valid,test}.jsonl`. | **Done** |
| **AI-11** | **Pure-Rust Gear 1 CPU Inference Engine** | `src/predictor.rs`: Loads `artifacts/gear1_model.json` in pure Rust and executes multi-head prediction + Best-of-N verifier filtering in **93.2 µs/query** on CPU with a **100.0% verifier pass rate**. | **Done** |
| **AI-12** | **End-to-End Evaluation & Prediction CLI** | `src/main.rs` (`predict`, `eval`): Evaluates held-out test splits and emits verifier-approved ghost-node completions ready for `Provenance::ai` insertion. | **Done** |

| ID | Task | Scope | Status |
|---|---|---|---|
| **AI-13** | **Web / API / Cloud Application TARA Corpus & Model Head** | `src/corpus.rs` (`DomainProfile`, `web_api_seed_scenarios`, `open_catalog_web_api_scenarios`), `src/dataset.rs` (`build_verified_for_domain`), `src/verifier.rs` (`Verifier::stride_services_cloud`), `src/main.rs` (`--domain embedded\|web-api\|all`), `scripts/fetch_open_cyber_catalogs.py` (`--domain web-api` -> `packs/open_cyber_web_api_en.json`): Opt-in Web/API/Cloud profile covering BOLA/IDOR, OAuth2/OIDC JWT bypass, Cloud IMDSv1 SSRF, SQL/GraphQL/OS command injection, API rate-limit/GraphQL batching DoS, Cloud IAM role assumption & cross-tenant storage misconfiguration, and 60 MITRE CAPEC Web/API execution-flow trees verified against `stride-services-cloud` (aligned with `factory/backlog.md` job `112-catalog-packs`), while keeping `--domain embedded` 100% isolated by default. | **Done** |
