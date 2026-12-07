# AegisTARA Local Small Model Evaluation Results (`098-assist-model`, D12)

This document records reproducible, uncontaminated `aegis-golden` benchmark
results comparing Apache-2.0 small open-weight models (`Qwen3-1.7B-4bit` and
`Qwen3-4B-4bit`) against their 4-bit MLX QLoRA adapters on Apple Silicon.

`crates/aegis-server/data/golden_tara_cases.json` is **strictly excluded** from
training and validation data (`verify_no_golden_leakage()` asserts `0` leaked
case IDs, `0` leaked `prompt_context` strings, `0` leaked Cases 1–5 expected
keys, and `0` duplicated Case 6 factor combinations before writing JSONL).

## Hardware & Runtime

| Field | Value |
|---|---|
| Models | `mlx-community/Qwen3-1.7B-4bit` (1.7B, Apache-2.0), `mlx-community/Qwen3-4B-4bit` (4B, Apache-2.0) |
| Hardware | Apple M2 Max, 32 GB unified memory, macOS 27.2.1 |
| Runtime | `mlx-lm` via `uv run --with mlx-lm` (deterministic greedy decoding, `temp = 0.0`) |
| Adapters | `tools/assist-model/adapters/qwen3-{1.7b,4b}-tara-lora` (gitignored) |

---

## Prompt `v2` + Gateway-Aligned Deduplicated SFT (`feat/assist-model-golden-quality`)

### Dataset & QLoRA Training Configuration

- **Dataset (`tools/assist-model/build_dataset.py`)**: 61 bilingual (EN + JA)
  gateway-aligned examples (`train.jsonl = 51`, `valid.jsonl = 10`) covering all
  three features (`threat_suggestions`, `damage_writer`, `rating_rationale`) in
  the exact `{"items":[{"key":"<Subject / Category>","rating":"<level>"}],"citations":["..."]}`
  schema, sourced from non-golden automotive/EU CRA/cloud scenarios, deduplicated
  `tools/aegis-ai/packs/open_cyber_{en,web_api_en}.json` batches, and the 6
  bilingual manual sample projects.
  - Duplicate item keys within any example: **0** (asserted by `test_assist_kit.py`)
  - Golden suite leakage: **0** (asserted by `verify_no_golden_leakage()`)
- **Training (`ITERS=60, LR=5e-5, LORA_LAYERS=8, BATCH_SIZE=2, MAX_SEQ_LEN=1024`)**:

| Model | Trainable Params | Val Loss (iter 1) | Val Loss (iter 20) | Val Loss (iter 40) | Val Loss (iter 60) |
|---|---:|---:|---:|---:|---:|
| `qwen3-1.7b-tara-lora` | `0.145%` (`2.490M / 1.72B`) | `3.887` | `0.528` | `0.397` | **`0.370`** |
| `qwen3-4b-tara-lora` | `0.091%` (`3.670M / 4.02B`) | `3.386` | `0.426` | `0.375` | **`0.345`** |

### Held-Out `aegis-golden` Benchmark (Suite `1.0.0`, Prompt `v2`)

Thresholds for all three features: `recall >= 0.667`, `precision >= 0.667`,
`rating_agreement >= 0.667`, `unresolved_citations == 0`.

#### Aggregate & Structural Diagnostics (Base vs. LoRA)

| Model | Valid JSON | `<Subject / Category>` Format | Valid Rating Enum | Unresolved Citations | Expected | Produced | Matched | Recall | Precision | Rating Agreement | `rating_rationale` Gate | Overall Gate |
|---|---|---|---|---:|---:|---:|---:|---:|---:|---:|---|---|
| `qwen3-1.7b-base` | 6/6 | 8/20 (40%) | 12/20 (60%) | **0** | 18 | 20 | 1 | 0.056 | 0.050 | 0.000 (0/1) | `false` | FAIL |
| `qwen3-1.7b-tara-lora` | **6/6** | 16/19 (84%) | **19/19 (100%)** | **0** | 18 | 19 | **3** | **0.167** | **0.158** | **1.000 (3/3)** | **`true` (PASS)** | FAIL |
| `qwen3-4b-base` | **6/6** | **16/16 (100%)** | **16/16 (100%)** | **0** | 18 | 16 | 1 | 0.056 | 0.062 | 0.000 (0/1) | `false` | FAIL |
| `qwen3-4b-tara-lora` | **6/6** | **19/19 (100%)** | **19/19 (100%)** | **0** | 18 | 19 | **3** | **0.167** | **0.158** | **1.000 (3/3)** | **`true` (PASS)** | FAIL |

#### Per-Feature `aegis-golden` Breakdown (Prompt `v2`)

| Feature | Model | Expected | Produced | Matched | Recall | Precision | Rating Agreement | Unresolved | `gate_allowed` |
|---|---|---:|---:|---:|---:|---:|---:|---:|---|
| `rating_rationale` | `qwen3-1.7b-base` | 3 | 5 | 1 | 0.333 | 0.200 | 0.000 (0/1) | 0 | `false` |
| `rating_rationale` | **`qwen3-1.7b-tara-lora`** | 3 | 4 | **3** | **1.000** | **0.750** | **1.000 (3/3)** | **0** | **`true`** |
| `rating_rationale` | `qwen3-4b-base` | 3 | 1 | 1 | 0.333 | 1.000 | 0.000 (0/1) | 0 | `false` |
| `rating_rationale` | **`qwen3-4b-tara-lora`** | 3 | 4 | **3** | **1.000** | **0.750** | **1.000 (3/3)** | **0** | **`true`** |
| `threat_suggestions` | all 4 models | 12 | 12 | 0 | 0.000 | 0.000 | 0.000 | 0 | `false` |
| `damage_writer` | all 4 models | 3 | 3 | 0 | 0.000 | 0.000 | 0.000 | 0 | `false` |

### Key Findings & Analysis

1. **Both LoRA adapters pass `aegis-golden` on `rating_rationale` (`gate_allowed: true`):**
   - Neither untuned base model passed `rating_rationale` (`0/1` rating agreement).
   - Both `qwen3-1.7b-tara-lora` and `qwen3-4b-tara-lora` achieved **`1.000` recall (3/3)**, **`0.750` precision (3/4 >= 0.667)**, **`1.000` rating agreement (3/3)**, and **`0` unresolved citations** on the held-out `iso21434-rating-rationale` case without any golden leakage.
2. **100% schema adherence and zero hallucinated citations on `qwen3-4b-tara-lora`:**
   - Compared to the `v1` LoRA baseline (which drifted off-schema on 5/6 cases and returned only 3 items total), `qwen3-4b-tara-lora` on `prompt v2` produced **`6/6` valid JSON**, **`19/19` distinct `<Subject / Category>` keys**, **`19/19` canonical rating enum values**, and **`0` unresolved citations**.
3. **Why Cases 1–5 (`threat_suggestions`, `damage_writer`) remain `0` under exact-string scoring:**
   - `crates/aegis-server/src/golden.rs` grades `Item.key` by exact normalized string equality, while `golden_tara_cases.json` v1.0.0 supplies only 1-sentence prose `prompt_context` without listing the project's canonical asset names.
   - Example outputs from `qwen3-4b-tara-lora` vs. expected golden keys:
     - `eu-cra-iiot-gateway-threats`: produced `"Web Admin UI / Elevation of Privilege"` (`high`) vs. expected `"Web Admin Interface / Elevation of Privilege"` (`high`) — semantically identical threat, category, and rating, rejected solely because `"UI"` != `"Interface"`.
     - `iso21434-tcu-damage`: produced `"Loss of eCall emergency service / Operational Disruption"` vs. expected `"eCall Service / Operational Disruption"`; context says `"GPS location telemetry"` and `"TLS client certificates"` while expected keys use `"Vehicle Location History"` and `"Fleet Credential Theft"`.
     - `iso21434-brake-ecu-threats`: produced `"Electronic braking ECU / Spoofing"` (`high`) and `"Diagnostic port / Tampering"` (`high`) vs. expected `"CAN-FD Braking Command / Spoofing"` (`high`) and `"Brake ECU Firmware / Tampering"` (`high`).
4. **Recommended next step for owner decision (no unilateral benchmark edits made):**
   - In live AegisTARA usage (`AiGateway`), the project already supplies exact named assets (`Asset.name`). Adding an asset-grounded golden suite (`suite_version: "2.0.0"`) that lists each case's canonical asset names in `prompt_context` (without revealing threat categories or ratings) will let `aegis-golden` measure `threat_suggestions` and `damage_writer` fairly while preserving strict deterministic exact-key scoring.

---

## Historical Baseline: Prompt `v1` (Pre-Alignment)

| Model | Prompt | Expected | Produced | Matched | Recall | Precision | Rating Agreement | Unresolved Citations | Gate Verdict |
|---|---|---:|---:|---:|---:|---:|---:|---:|---|
| `qwen3-1.7b-base` | `v1` | 18 | 21 | 0 | 0.000 | 0.000 | 0.000 (0/0) | 0 | FAIL |
| `qwen3-1.7b-tara-lora` | `v1` | 18 | 3 | 0 | 0.000 | 0.000 | 0.000 (0/0) | 0 | FAIL |
