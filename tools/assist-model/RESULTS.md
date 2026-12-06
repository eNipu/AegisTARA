# AegisTARA Local Small Model Evaluation Results (`098-assist-model`, D12)

This document records reproducible, uncontaminated `aegis-golden` benchmark
results comparing the base Apache-2.0 small model (`mlx-community/Qwen3-1.7B-4bit`)
against our 4-bit MLX QLoRA adapter (`qwen3-1.7b-tara-lora`).

`crates/aegis-server/data/golden_tara_cases.json` was **strictly excluded** from
training and validation data (`0` leaked case IDs or prompt contexts verified).

## Model, License & Hardware

| Field | Value |
|---|---|
| Base model | `mlx-community/Qwen3-1.7B-4bit` (4-bit quantized Qwen3-1.7B) |
| Model license | **Apache-2.0** |
| Adapter | `tools/assist-model/adapters/aegis-tara-lora` (not tracked in git) |
| Hardware | Apple M2 Max, 32 GB unified memory, macOS 27.2.1 |
| Runtime | `mlx-lm` via `uv run --with mlx-lm` |

## Dataset & QLoRA Training Configuration

- **Dataset (`tools/assist-model/build_dataset.py`)**: 63 bilingual (EN + JA)
  chat examples built from `crates/aegis-model/packs/`, `library-demo.json`,
  `packs/catalogs/*.json`, and `docs/manual/samples/{en,ja}/{ecu,gateway,telematics}`:
  - `train.jsonl`: 53 rows
  - `valid.jsonl`: 10 rows
  - Golden suite leakage: **0**
- **Training (`bash tools/assist-model/train_mlx_lora.sh`)**:
  - Method: MLX 4-bit QLoRA, `lora_layers = 8`, `rank = 8`, `grad_checkpoint = true`
  - Trainable parameters: `0.145%` (`2.490M / 1720.575M`)
  - Optimizer: Adam, `lr = 1e-4`, `batch_size = 2`, `iters = 60`, `max_seq_length = 1024`
  - Throughput: `~970–1,005 tok/s` (`20.7k` tokens total)

| Iteration | Train Loss | Validation Loss |
|---:|---:|---:|
| 1 | — | 5.236 |
| 10 | 2.842 | — |
| 20 | 0.785 | 0.510 |
| 30 | 0.412 | — |
| 40 | 0.373 | 0.374 |
| 50 | 0.331 | — |
| 60 | 0.176 | 0.269 |

## Held-Out `aegis-golden` Benchmark (Suite `1.0.0`, Prompt `v1`)

Commands run:

```bash
uv run --with mlx-lm python tools/assist-model/eval_golden_mlx.py \
  --adapter-path "" --out tools/assist-model/data/golden_base.json
uv run --with mlx-lm python tools/assist-model/eval_golden_mlx.py \
  --out tools/assist-model/data/golden_lora.json

cargo run --locked -p aegis-server --bin aegis-golden -- \
  --suite builtin --prompt v1 --model qwen3-1.7b-base \
  --mode answers-file --answers tools/assist-model/data/golden_base.json
cargo run --locked -p aegis-server --bin aegis-golden -- \
  --suite builtin --prompt v1 --model qwen3-1.7b-tara-lora \
  --mode answers-file --answers tools/assist-model/data/golden_lora.json
```

Thresholds for all three features: `recall >= 0.667`, `precision >= 0.667`,
`rating_agreement >= 0.667`, `unresolved_citations == 0`.

### Aggregate Results (Base vs. LoRA)

| Model | Expected | Produced | Matched | Recall | Precision | Rating Agreement | Unresolved Citations | Gate Verdict |
|---|---:|---:|---:|---:|---:|---:|---:|---|
| `qwen3-1.7b-base` | 18 | 21 | 0 | 0.000 | 0.000 | 0.000 (0/0) | **0** | **FAIL** (`passed: false`) |
| `qwen3-1.7b-tara-lora` | 18 | 3 | 0 | 0.000 | 0.000 | 0.000 (0/0) | **0** | **FAIL** (`passed: false`) |

### Per-Feature Breakdown

| Feature | Model | Expected | Produced | Matched | Recall | Precision | Rating Agreement | Unresolved Citations | `gate_allowed` |
|---|---|---:|---:|---:|---:|---:|---:|---:|---|
| `threat_suggestions` | `qwen3-1.7b-base` | 12 | 16 | 0 | 0.000 | 0.000 | 0.000 | 0 | `false` |
| `threat_suggestions` | `qwen3-1.7b-tara-lora` | 12 | 3 | 0 | 0.000 | 0.000 | 0.000 | 0 | `false` |
| `damage_writer` | `qwen3-1.7b-base` | 3 | 3 | 0 | 0.000 | 0.000 | 0.000 | 0 | `false` |
| `damage_writer` | `qwen3-1.7b-tara-lora` | 3 | 0 | 0 | 0.000 | 0.000 | 0.000 | 0 | `false` |
| `rating_rationale` | `qwen3-1.7b-base` | 3 | 2 | 0 | 0.000 | 0.000 | 0.000 | 0 | `false` |
| `rating_rationale` | `qwen3-1.7b-tara-lora` | 3 | 0 | 0 | 0.000 | 0.000 | 0.000 | 0 | `false` |

### Per-Case Breakdown

| Case ID | Feature | Base (`produced / matched / unresolved`) | LoRA (`produced / matched / unresolved`) | Shortfalls (Both) |
|---|---|---:|---:|---|
| `iso21434-brake-ecu-threats` | `threat_suggestions` | 3 / 0 / 0 | 0 / 0 / 0 | Recall, Precision, RatingAgreement |
| `iso21434-gateway-threats` | `threat_suggestions` | 5 / 0 / 0 | 0 / 0 / 0 | Recall, Precision, RatingAgreement |
| `iso21434-tcu-damage` | `damage_writer` | 3 / 0 / 0 | 0 / 0 / 0 | Recall, Precision, RatingAgreement |
| `iso21434-ota-threats` | `threat_suggestions` | 4 / 0 / 0 | 3 / 0 / 0 | Recall, Precision, RatingAgreement |
| `eu-cra-iiot-gateway-threats` | `threat_suggestions` | 4 / 0 / 0 | 0 / 0 / 0 | Recall, Precision, RatingAgreement |
| `iso21434-rating-rationale` | `rating_rationale` | 2 / 0 / 0 | 0 / 0 / 0 | Recall, Precision, RatingAgreement |

## Analysis of Shortfalls & Next Steps

1. **Zero hallucinated citations (both models)**: Neither the base model nor the
   LoRA adapter emitted any citation outside the allowed `citable` list
   (`unresolved == 0` on all 6 cases).
2. **Exact-key mismatch on `aegis-golden`**: `aegis-golden` scores `Item.key` by
   exact normalized string equality against expert-authored keys (e.g.
   `"CAN-FD Braking Command / Spoofing"`, `"Vehicle Location History / Privacy Loss"`,
   `"Elapsed Time / Months"`). The `v1` evaluation prompt in `eval_golden_mlx.py`
   only requested `{"items":[{"key":"...","rating":"..."}],"citations":["..."]}`
   without specifying the `<Asset / Threat Category>` key convention or rating
   vocabulary (`low`/`medium`/`high` vs `negligible`/`moderate`/`major`/`severe`).
   As a result, `qwen3-1.7b-base` placed catalog IDs (`UN-R155-4.3.1`,
   `CAPEC-115`, `ISO-18045-CEM`) into `key` instead of `<Asset / Threat Category>`
   strings, yielding `0` exact-key matches despite valid JSON and grounded
   citations.
3. **Small-dataset SFT schema drift in LoRA**: Training 60 iterations (~2.26
   epochs) on 53 SFT examples lowered validation loss from `5.236` to `0.269`,
   but because the SFT targets use different JSON shapes (`{"threats": ...}`,
   `{"damage_scenarios": ...}`, `{"catalog_ref": ...}`) than the golden harness
   schema (`{"items": [...], "citations": [...]}`), the LoRA adapter drifted away
   from the golden JSON schema on 5 of 6 cases (returning `0` parsed items) and
   emitted numeric ratings (`5`) on `iso21434-ota-threats`.
4. **Golden gate working as designed (AI-06)**: Because both models failed the
   `0.667` thresholds, `aegis-golden` exited non-zero (`1`) and marked
   `gate_allowed: false` for all features, blocking promotion to production or
   `Restricted` projects until quality passes.
5. **Recommended follow-ups**:
   - Align SFT training schemas with AegisTARA's structured gateway schemas and
     expand the dataset beyond 53 rows with diverse non-golden synthetic TARA
     examples using `<Asset / Threat Category>` keys and canonical rating enums.
   - Evaluate `mlx-community/Qwen3-4B-4bit` (Apache-2.0, ~3.2 GB RAM) and
     lower LoRA epochs/rank or mix general JSON-instruction data to prevent
     schema overfitting.
