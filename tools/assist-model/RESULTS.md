# Local model results

Why each model was or was not chosen, and what was tuned, in plain words:
[`docs/ai-model-history.md`](../../docs/ai-model-history.md).

Two measurements. The first is about what the app asks today; the second is about the older answer
shape and stays below for comparison.

## What a local model finds that the analyst missed (2026-12-26)

**Result: use Qwen4-35B-A3B as it is.** It found 99 of 260 hidden entries again, about twice as many
as any smaller model, and 84% of its ideas were rated good. Tuning did not bring a small model near
it: the tuned Qwen3-8B found 44, fewer than the 53 without tuning, and nearly one idea in five was
wrong. A cloud model was not measured; that needs an account and the owner's word.

### The test

Parts of eight analyses written by hand (six English examples, the museum demo in English and in
Japanese) are hidden, and the model is asked what is missing: 167 questions about 260 hidden entries
(76 threat scenarios, 49 damage scenarios, 135 attack paths). 16 more questions hide the authors'
texts and ask why each of 113 threats and damage scenarios belongs in the analysis. Every question
goes through the server's own gateway, with its prompts and its checks, as in the app.

None of these analyses was used for training. The practice data comes from 44 products a larger
model invented; whole products are held back for the training's own check.

A judge, Qwen4-35B-A3B again, says which hidden entries came back and rates each idea and reason.
It judges itself in its own row, so that row may be flattering; a reading without the model names
(below) also puts it far ahead.

### Missed entries

"Found again" is strict: the same attack by the same way in, or the same harm to the same people. An
idea that was not hidden can still be a good one, so read both columns.

| Model | Model file | Found again, of 260 | Same asset and category, of 76 threats | Threats rated good | Damage scenarios rated good | Attack paths rated good | All ideas rated wrong |
|---|---:|---:|---:|---:|---:|---:|---:|
| **Qwen4-35B-A3B** (`UD-IQ1_S`), as it is | 21.3 GB | **99 (38%)** | **56 (74%)** | **115 of 128 (90%)** | **62 of 78 (79%)** | **337 of 404 (83%)** | 13 of 610 (2%) |
| Qwen3-8B (`Q4_K_M`), tuned on 481 practice answers | 5.0 GB | 44 (17%) | 25 (33%) | 51 of 118 (43%) | 33 of 76 (43%) | 145 of 270 (54%) | 90 of 464 (19%) |
| Qwen3-8B (`Q4_K_M`), as it is | 5.0 GB | 53 (20%) | 42 (55%) | 50 of 128 (39%) | 40 of 80 (50%) | 167 of 404 (41%) | 43 of 612 (7%) |
| Qwen3-4B (`Q4_K_M`), as it is | 2.5 GB | 50 (19%) | 33 (43%) | 34 of 123 (28%) | 38 of 80 (48%) | 109 of 403 (27%) | 69 of 606 (11%) |
| Qwen3-4B (`Q4_K_M`), tuned on 416 practice answers | 2.5 GB | 26 (10%) | 16 (21%) | 28 of 70 (40%) | 37 of 75 (49%) | 137 of 268 (51%) | 62 of 413 (15%) |

### Reasons

"Specific" means that the reason names what in this product allows it, or who is harmed and how.

| Model | Reasons of its own ideas that are specific | Entries that were there already: reasons delivered | of these specific |
|---|---:|---:|---:|
| **Qwen4-35B-A3B**, as it is | **532 of 610 (87%)** | **113 of 113** | **109 (96%)** |
| Qwen3-8B, tuned on 481 practice answers | 216 of 464 (47%) | 113 of 113 | 56 (50%) |
| Qwen3-8B, as it is | 262 of 612 (43%) | 113 of 113 | 49 (43%) |
| Qwen3-4B, as it is | 160 of 606 (26%) | not measured | |
| Qwen3-4B, tuned on 416 practice answers | 147 of 413 (36%) | not measured | |

Japanese rests on one analysis with 26 of the 167 questions: 68 of the 90 ideas of the 35B were
rated good there, 2 of 16 reasons for existing entries were wrong.

### A reading without the model names

30 ideas in ten questions, read by the engineer who built this (an AI agent), not by a security
analyst: good, generic and wrong ideas were 24, 5 and 1 for the 35B, 3, 21 and 6 for the 8B as it is,
3, 20 and 7 for the 4B as it is, and 4, 9 and 10 (of 23) for the tuned 4B. The judge is kinder to the
small models than this reading. **An analyst has not rated any of this yet.**

### The built-in suite, which decides about the approval

Suite 2.2.0, 117 questions, Qwen4-35B-A3B, one run on an Apple M2 Max with 32 GB in 19 minutes
(2026-12-27, with the prompts of the second look; the approval counts the first look only):

| Feature | Questions | Delivered | Right | Approved from | Result |
|---|---:|---:|---:|---|---|
| Open threats by the methodology | 10 | 88 of 88 | 88 of 88 | 99% | approved |
| Damage scenario draft | 10 | 20 of 20 | 20 of 20 | 99% | approved |
| Rating reasons | 11 | 23 of 23 | 23 of 23 | 99% | approved |
| Report summary | 8 | 48 of 48 | 48 of 48 | 99% | approved |
| Translation | 14 | 37 of 37 | 37 of 37 | 99% | approved |
| Reasons for existing entries | 16 | 112 of 113 | 112 of 112 | 95% | approved |
| Missed attack paths: a usable path | 16 | 16 of 16 | | 95% | approved |
| Missed threats, same asset and category | 16 | 75 of 76 | | 65% | approved |
| Missed damage scenarios, same asset | 16 | 36 of 49 | | 65% | approved |

- "Right" compares facts (the asset, the category, the rating, counts, numbers and IDs), not how well
  a text reads.
- **99% holds for the features that put known facts into words. It does not hold for finding what
  was missed**, and no figure here says it does.
- **75 of 76 flatters**: the model gets the pairs of asset and category that no threat covers, and here
  those are the hidden ones. It was 55 of 76 before it got them.
- The run before this one, on the same day, had 87 of 88 open threats and no approval for them.
  Asked to write one refused text again, the model wrote all of them into it, because the question
  still listed every line. It is now told that the others are done. The affected question, asked 16
  times among others, gave 125 of 128 texts before and 128 of 128 after.
- On 2026-12-26 a run had 87 of 88 for another reason: a check refused texts
  that did not repeat every word of the asset's name ("Payment service availability"). It now asks
  for more than half of the words. Of 597 pairs of a text and another asset of the same project, 10
  would pass that check, none passed the old one.
- One run is one sample. Rare misses show only over many runs.

### Asking differently (2026-12-27)

The same model, the same 260 hidden entries, the same judge; only the way of asking changed.

**Result: a second look that knows the first one finds 126 of 260 instead of 99.** The app has it now:
press the button again. Before, a second press asked the same question and brought the same ideas,
rejected ones too.

| | One look | Two looks | One look: rated good, wrong | What the second look adds: rated good, wrong |
|---|---:|---:|---:|---:|
| Threat scenarios, of 76 | 41 | **52** | 85%, 1% | 65%, 2% |
| Damage scenarios, of 49 | 23 | **29** | 84%, 0% | 48%, 4% |
| Attack paths, of 135 | 35 | **45** | 82%, 4% | 65%, 8% |
| All, of 260 | 99 | **126 (48%)** | | |

- The way to ask for attack paths was chosen on three of the analyses. On the other five, of whose misses
  only a handful had been read, it holds as well: 22 of 92 paths after one look, 29 after two. The
  questions for threats and damage scenarios were compared on all eight.
- The second look costs more reading for each new find, and its ideas are weaker. Of its damage
  scenarios 43% say what is there already in other words.
- The model now gets the pairs of asset and kind of attack that no threat covers. It names the right
  pair for 75 of 76 hidden threats, up from 56. **That flatters:** in these analyses every pair that is
  allowed has exactly one threat, so the open pairs are the hidden ones. Whether the way in is the
  same, which is what the table counts, did not improve.
- One run differs from the next by about 3 of 43 paths, or 6 of 49 damage scenarios, with the same
  question. Smaller differences mean nothing.

What was tried on the attack paths of three analyses (43 hidden), before the choice was made:

| Way of asking | Found | Ideas for each question | Words written, in tokens |
|---|---:|---:|---:|
| As before, up to 3 ideas (two runs) | 12 and 15 | 3 | 571 |
| Up to 6 ideas | 18 | 6 | 1,055 |
| With the other attack trees of the analysis as examples | 16 | 6 | 1,008 |
| First one line for every place in the product, then choose | 12 | 6 | 1,409 |
| With the 61 top patterns of CAPEC to choose from | 12 | 6 | 1,150 |
| The same, told to prefer simple tricks | 15 | 6 | 1,121 |
| First one line for every CAPEC pattern, then choose | 14 | 6 | 2,332 |
| Two ideas for each of six areas (CAPEC's domains of attack) | 20 | 11 | 1,966 |
| Up to 6 ideas, and the model may think first | 15 | 6 | 2,547 |
| **All of these runs together** | **30** | | |

- **The model knows about twice as much as it says when it is asked once.** No single question brings it
  out; different questions together do. That is why the second look asks in another way instead of
  asking for more.
- Left alone it goes from connection to connection and forgets the plain tricks: leaked passwords, a
  former owner, a missing check, a deceived operator.
- Checklists and thinking first did not help. For the same number of ideas they took up to 2.6 times as
  long.

### Another model of the same size: Inkling-2-Mini (2026-12-27)

66 of the 167 questions, 159 hidden entries: all questions about threats and damage scenarios, and every
fourth about attack paths. Two looks for each question, the server's own prompts and checks, both models
on the same M2 Max, the 35B as the judge.

**Result: the 35B stays. Inkling has ideas of the same quality, but is more than three times as slow, and
a quarter of its questions ran over the four minutes the app waits for an answer.**

| | Qwen4-35B-A3B (`UD-IQ1_S`, 21.3 GB) | Inkling-2-Mini (`UD-Q4_K_M`, 16.6 GB) |
|---|---:|---:|
| Questions answered in time, of 66 | 66 | 49 |
| Found again, of 159 | **90** | 56 |
| Only the 49 questions both answered: found again, of 99 | 56 | 56 |
| Attack paths found again, of 34 | 12 | 16 |
| Ideas rated good | 467 of 662 (71%) | 322 of 416 (77%) |
| Ideas rated wrong | 22 (3%) | 10 (2%) |
| Reasons rated specific | 559 of 662 (84%) | 361 of 416 (87%) |
| One answer, on average | 31 seconds, four at once | 104 seconds, two at once |

- **It only works when it may think.** With thinking switched off (`--reasoning-budget 0`, what the app's
  local setup does) it wrote empty thoughts until the limit; with `reasoning_effort` `none` it never came to an
  end; with its usual effort it did not finish in four minutes. With `low` it answers.
- Of the 17 questions without an answer 9 are about damage scenarios, 6 about threats and 2 about paths. The
  tool counts both looks as lost when one runs over the time; the app would keep the first.
- 16 against 12 attack paths is no proof of anything: 10 were found by Inkling only, 6 by the 35B only.
- Together the two found 109 of 159. That is four looks instead of two, and it was not measured what four
  looks of the 35B alone find. Two models of this size also need twice the memory.
- The judge is the 35B, which may favour its own ideas. It rated Inkling's no worse.

### What tuning did

- The practice answers are the 35B's own, without the ones that failed the gateway's checks or
  that the same model, asked again as a judge, did not call good with a specific reason.
- First round, Qwen3-4B, 416 rows: it found 26 hidden entries instead of 50. 49% of its ideas were
  good (30% before) and 15% wrong (11% before).
- Second round, Qwen3-8B, 481 rows from the gateway's own questions, reasons for existing entries
  included: it found 44 instead of 53. 49% of its ideas were good (42% before) and 19% wrong (7%
  before). In a small reading by the same AI engineer, 10 of its 15 ideas were good against 4 of 18
  without tuning: more concrete, but with invented facts in the reasons. The style gave the two
  away, so that reading was not blind.
- The tuned 8B does not reach the approval for missed threats (25 of 76, 65% needed) or missed
  damage scenarios (31 of 49), so the server would refuse both features with it.
- So the adapter is not trained further. The next data should be what analysts accept, edit and
  reject in the app, with the customer's consent, not more invented products.

### Costs

- An answer of the 35B takes 12 to 23 seconds on the M2 Max, 30 to 55 seconds with four at once.
- With the settings of `deploy/compose.assist.yaml` (two requests at a time, 32,768 tokens of context)
  four very large Japanese questions of about 9,000 tokens each took 101 seconds on the same
  machine. The container image itself was not built, nor run on a graphics card.
- Impact ratings are not asked for: the best local model matched 18 of 74 ratings of the examples'
  authors, 25 with the scale explained (`model_only_baseline.py`).

How to repeat all of this: [`missed/README.md`](missed/README.md).

---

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
