# AegisTARA AI Data & Model Engineering Playbook

This playbook defines the end-to-end engineering, research, review, and verification
standards for training and operating local small open-weight models in AegisTARA
(`tools/assist-model/`, `tools/aegis-ai/`, and `crates/aegis-server/src/ai_gateway/`).

It implements Decision **D12** (*AI proposes, the deterministic engine computes,
a human decides*) and Decision **D5** (strict open-source license hygiene).

Two kits exist. `tools/assist-model/missed/` trains and measures what the app asks today:
threats, damages and attack paths the analyst missed, each with its reason. The scripts in
`tools/assist-model/` itself train the older `items` shape, which the gateway no longer asks
for; they stay for comparison with golden suite 1.0.0. Figures: `tools/assist-model/RESULTS.md`.

---

## 1. How to Evaluate the Data

Never start training before auditing the dataset across five measurable dimensions:

1. **Leakage & Contamination Audit (Zero Tolerance)**
   - Held-out evaluation sets (`crates/aegis-server/data/golden_tara_cases.json`)
     must **never** be read during example generation.
   - Run automated post-build assertions (`verify_no_golden_leakage()` in
     `tools/assist-model/build_dataset.py`) verifying:
     - `0` golden case IDs in any system/user/assistant message.
     - `0` golden `prompt_context` substrings in any message.
     - `0` golden expected keys from held-out threat/damage cases.
     - `0` exact factor-set collisions on held-out attack-potential rationale cases.
   - For larger synthetic corpora (>1,000 rows), add 8-gram / MinHash near-duplicate
     checks (`Jaccard < 0.7`) against all held-out prompts and expected outputs.

2. **Schema, Enum & Grounding Validity (100% Required)**
   - Parse every assistant target as strict JSON (no trailing prose or markdown
     fences).
   - Verify required keys exist (`items`, `citations`), every `key` follows the
     canonical `<Subject / Category>` format with `" / "`, and every `rating`
     belongs to the feature's closed vocabulary (`low|medium|high`,
     `negligible|moderate|major|severe`, or `very_low|low|medium|high`).
   - Verify **zero duplicate keys** inside any single example's `items` array
     (duplicate items in SFT directly induce repetition collapse in small LoRA
     models).
   - Verify **100% citation grounding**: every entry in `citations` must appear
     verbatim in the prompt's `Allowed citations` list, and no catalog ID may
     appear inside `item.key`.

3. **Deterministic Compiler Verification (`aegis-model`)**
   - For attack-tree and DSL datasets (`tools/aegis-ai`), every candidate tree
     that is kept must pass `aegis_model::AttackTree` DAG/acyclic checks, `Methodology`
     vocabulary checks, `evaluate(MaxMin)`, and `Project::lint()` with zero
     errors. A pass rate measured after this filter is always `100%` and says
     nothing about the model.

4. **Distribution Balance & Coverage**
   - Measure row counts per feature (`threat_suggestions`, `damage_writer`,
     `rating_rationale`), per domain (automotive ISO 21434 / UN R155, EU CRA
     products, Web/API/Cloud STRIDE), and per language (`en`, `ja`).
   - Flag severe class imbalance (e.g., >80% of ratings being `high` or >80% of
     impacts being `Operational Disruption`), which biases small models toward
     predicting the majority class.

5. **Token Length & Truncation Check**
   - Measure tokenized prompt + completion lengths against `MAX_SEQ_LEN`
     (default `1024`). If >1% of examples exceed `MAX_SEQ_LEN`, either shorten
     contexts or raise `MAX_SEQ_LEN` so assistant JSON completions are never
     silently truncated during training.

---

## 2. How to Engineer the Data

1. **1:1 Schema Alignment Between SFT and Inference**
   - Training targets must use the **exact** system prompt, user prompt layout,
     and JSON output schema used at inference. The gateway has the only copy;
     take them from `aegis-golden --mode prompts`, as `missed/kit.py` does, and
     never write them down a second time.
   - On suite 1.0.0 (6 cases, so one answer moves a score by a third), aligning SFT targets from
     mixed schemas (`{"threats":...}`, `{"catalog_ref":...}`) to the unified
     `{"items":[{"key":"...","rating":"..."}],"citations":["..."]}` schema lifted
     `Qwen3-4B-4bit` LoRA from `1/6` valid JSON (`0%` `rating_rationale`) to
     `6/6` valid JSON, `100%` `<Subject / Category>` formatting, and a passing
     `rating_rationale` gate (`1.000` recall, `0.750` precision, `1.000` rating
     agreement, `0` unresolved citations).

2. **Canonical Key & Vocabulary Normalization**
   - `threat_suggestions`: `<Concise Asset or Interface / STRIDE Category>`,
     ratings in `{low, medium, high}`.
   - `damage_writer`: `<Concise Harm or Asset Impact / Impact Category>`
     (`Safety Loss`, `Financial Loss`, `Operational Disruption`, `Privacy Loss`),
     ratings in `{negligible, moderate, major, severe}`.
   - `rating_rationale`: ISO/IEC 18045 / ISO 21434 Annex G `<Factor / Level>`
     pairs, ratings in `{very_low, low, medium, high}`.

3. **Per-Example & Global Deduplication**
   - Deduplicate scenarios before batching into multi-item examples so no
     training row ever repeats the same `key` twice.
   - Deduplicate near-identical prompts globally across splits so validation loss
     reflects genuine generalization rather than memorization.

4. **Hard Negatives, Refusals & Preference Pairs (DPO)**
   - Include explicit refusal / strict-grounding examples where the user asks to
     cite an unlisted catalog ID or override an engine-computed risk number.
   - Synthesize `(prompt, chosen, rejected)` preference pairs targeting concrete
     failure modes (hallucinated citations, malformed keys, duplicate siblings,
     invalid enums, single-child gates), following `tools/aegis-ai/src/dpo.rs`.

5. **Deterministic Stratified Splits**
   - Use fixed RNG seeds (`random.Random(42)`) and stratify `train` / `valid`
     (85/15) by feature and domain so validation loss tracks all features evenly.

---

## 3. Best Way to Create Datasets from Public Sources

1. **License-First Provenance Policy (D5 & D12)**
   - Only ingest sources with clear permissive/public licenses and keep
     attribution metadata:
     - **MITRE EMB3D** (Apache-2.0 / public threat model)
     - **MITRE CAPEC** & **MITRE ATT&CK** (STIX 2.1, MITRE terms with attribution)
     - **MITRE CWE** (public weakness taxonomy)
     - **OWASP Top 10 / OWASP API Security Top 10** (CC-BY-SA 4.0)
     - **UN R155 Annex 5** public threat tables & **EU CRA Annex I** public
       regulatory text
     - **NIST NVD / CISA KEV** (public domain)
   - **Never ingest** copyrighted ISO/SAE 21434 standard text, commercial TARA
     tool exports, or customer/NDA project data into shared training corpora.

2. **Compiler-in-the-Loop Grounding**
   - Transform raw public catalog records into AegisTARA domain entities
     (`Asset`, `ThreatScenario`, `DamageScenario`, `AttackTree`), then compile
     and verify every record through `crates/aegis-model` before exporting SFT
     or DPO JSONL (`tools/aegis-ai/scripts/fetch_open_cyber_catalogs.py` +
     `aegis-ai generate --domain embedded|web-api|all`).

3. **Verifier-Guided Synthetic Expansion (Teacher-Student)**
   - Expand domain diversity across distinct systems (e.g., BMS, Powertrain
     Inverter, ADAS Radar, IVI, BCM, V2X OBU, EV Charger, Smart Meter, Medical
     Infusion Pump, Cloud Companion API) using structured prompts, then keep
     **only** outputs that pass:
     1. Strict JSON schema & rating enum validation.
     2. Citation subset check against the prompt's `Allowed citations`.
     3. Per-example unique-key check.
     4. `verify_no_golden_leakage()` against the held-out golden suite.
     5. Optional `aegis-model` structural/lint compilation.

4. **Bilingual EN + JA Curation**
   - Keep canonical JSON field names, STRIDE/impact categories, and rating enums
     in English while localizing component/asset/damage descriptions in Japanese
     using the project glossary (job `068`), ensuring deterministic parsing across
     locales.

---

## 4. How to Train

1. **Base Model Selection (Apache-2.0 / MIT Only)**
   - Prefer compact 1.7B–4B open-weight models that run locally on developer
     laptops and air-gapped on-prem servers without cloud egress:
     - `Qwen3-4B` (`mlx-community/Qwen3-4B-4bit`, Apache-2.0, ~3.2 GB RAM) —
       best overall JSON/instruction adherence and EN+JA fluency.
     - `Qwen3-1.7B` (`mlx-community/Qwen3-1.7B-4bit`, Apache-2.0, ~1.5 GB RAM) —
       ultra-low-RAM default for 8 GB machines.
     - Alternatives: `Gemma 4 E2B/E4B` (Apache-2.0), `Phi-4-mini` (MIT),
       `Granite-4.0-H-Micro` (Apache-2.0).

2. **Local Apple Silicon Training (MLX 4-bit QLoRA)**
   - Build and test the dataset first:
     ```bash
     python3 tools/assist-model/build_dataset.py
     python3 -m unittest -v tools/assist-model/test_assist_kit.py
     ```
   - Train with conservative LoRA hyperparameters to avoid overfitting small
     curated corpora (~1.5–2.5 epochs):
     ```bash
     MODEL=mlx-community/Qwen3-4B-4bit \
     ADAPTER_DIR=tools/assist-model/adapters/qwen3-4b-tara-lora \
     ITERS=60 LR=5e-5 LORA_LAYERS=8 BATCH_SIZE=2 MAX_SEQ_LEN=1024 \
     bash tools/assist-model/train_mlx_lora.sh
     ```
   - Monitor validation loss every 20 steps; stop at the validation minimum
     (e.g., iter 60 where val loss plateaus around `0.34–0.37` before rising).

3. **Linux GPU Training & Containerized GGUF Deployment**
   - For server-scale training on Linux GPUs, use the same `train.jsonl` /
     `valid.jsonl` chat format with `trl` / `peft` / `unsloth` (4-bit QLoRA or
     DoRA, `lr = 5e-5`, cosine decay, gradient checkpointing).
   - Fuse the LoRA adapter into the base weights, quantize to `Q4_K_M` GGUF,
     mount read-only at `/models`, and serve behind `deploy/Dockerfile.assist-model`
     and `deploy/compose.assist.yaml` on the internal `backend` network
     (`data_leaves_company = false`).

4. **Artifact & Cache Hygiene**
   - Never commit model weights, GGUFs, adapters, or generated JSONL into Git
     (`tools/assist-model/data/` and `tools/assist-model/adapters/` are
     gitignored).
   - Preserve `~/.cache/huggingface/hub/` and trained `adapters/` locally as
     reusable progress across experiments; record every run's exact
     hyperparameters and loss curves in `tools/assist-model/RESULTS.md`.

---

## 5. Best Approach Based on Research

1. **Neuro-Symbolic Separation (Small Specialist + Deterministic Engine)**
   - Research on tool-augmented LLMs (*Toolformer*, neuro-symbolic verification)
     shows that delegating arithmetic, graph evaluation, and constraint
     checking to deterministic code eliminates hallucinated numbers. In
     AegisTARA, the LLM **never** computes risk scores; `aegis-model` evaluates
     every attack tree, feasibility, and risk matrix deterministically.

2. **Curated Data Quality Over Raw Volume (*LIMA*, *Phi*, *Orca*)**
   - Small models (1.7B–4B) gain far more from 100–2,000 high-signal,
     schema-aligned, deduplicated examples than from 100k noisy scrapes.
     Format consistency and zero label noise are the highest-leverage levers.

3. **Parameter-Efficient Adaptation (QLoRA / DoRA / RSLoRA)**
   - 4-bit QLoRA (*Dettmers et al.*) and weight-decomposed DoRA (*Liu et al.*)
     match full fine-tuning on narrow domain formatting tasks while keeping peak
     RAM under 4 GB and preserving general reasoning when trained with low
     learning rates (`2e-5`–`5e-5`) and early stopping.

4. **Verifier-Guided Rejection Sampling (*STaR*) + Preference Optimization (DPO / SimPO / ORPO)**
   - Pair SFT with Best-of-N verifier filtering (`tools/aegis-ai/src/verifier.rs`)
     and offline preference optimization (`DPO` / `SimPO`) on verifier-rejected
     negatives. This directly penalizes duplicate items, ungrounded citations,
     and invalid enums that cross-entropy SFT alone under-penalizes.

5. **Constrained / Grammar-Guided Decoding at Serving Time**
   - The gateway sends a JSON schema with every request, with the project's own
     assets, damage scenarios and places as closed lists. This fixes the shape
     and the names, not the content: an answer that is cut off, repeats the
     analysis or states an invented number is still refused by the checks after it.

6. **Retrieval-Augmented Generation (RAG) Over Weight Memorization**
   - Keep volatile catalog entries (CAPEC, ATT&CK, EMB3D, company library items,
     CVEs) in `aegis_server::semantic_search` + `LibraryIndex` rather than
     baking them into weights. That search uses a hashing embedder, not a neural
     model: it finds shared words and a built-in list of EN/JA concepts, not
     meaning in general. Use the model for structured synthesis over
     retrieved context.

---

## 6. How to Improve Models Iteratively

Run a disciplined, single-axis error-driven loop (always with deterministic
greedy decoding `temp = 0.0` so deltas are real, not sampling noise):

| Observed Failure Mode | Root Cause | Targeted Fix |
|---|---|---|
| Malformed JSON or extra prose | Schema mismatch or weak instruction following | Align SFT targets 1:1 with gateway JSON; enable JSON-schema constrained decoding in serving |
| Duplicate items in output array | Duplicate keys in batched SFT rows | Deduplicate every SFT batch + assert uniqueness in `test_assist_kit.py` + add explicit distinct-key rule |
| Catalog IDs placed in `item.key` | Ambiguous key format in prompt | Specify `<Subject / Category>` with explicit negative rule + aligned SFT |
| Unresolved / hallucinated citations | Missing grounding pressure | Add refusal/grounding SFT examples + DPO negatives + server-side `validate_output` hard block |
| Wrong rating polarity (e.g. `medium` for `Expert`) | Under-specified scale mapping | Document ISO 18045 directionality in prompt + balance rating distribution in SFT |
| Weak reasoning on complex contexts | 1.7B capacity ceiling | Upgrade base to `Qwen3-4B-4bit` (Apache-2.0) and expand diverse verified scenarios |
| Semantically right items failing exact-key match | Free-form prose lacks canonical asset names | Pass canonical project asset names in context (mirroring live `AiGateway`) via versioned golden suite `2.0.0` |

Always log each iteration's config, loss curve, structural diagnostics, and
`aegis-golden` scores side-by-side in `tools/assist-model/RESULTS.md`.

---

## 7. Guideline to Review Datasets and Models

### Dataset Review Checklist
- [ ] **License & Provenance:** Every source is Apache-2.0, MIT, CC-BY, BSD, or public regulatory text with attribution preserved; zero copyrighted ISO text and zero customer/NDA data.
- [ ] **Zero Golden Contamination:** `verify_no_golden_leakage()` passes; no golden case IDs, prompt contexts, or held-out expected keys appear in `train.jsonl` or `valid.jsonl`.
- [ ] **Hygiene & Balance:** `test_assist_kit.py` passes (100% valid JSON, `<Subject / Category>` format, valid rating enums, zero duplicate keys per example, 100% grounded citations); feature/domain/rating distributions are balanced.
- [ ] **Domain Expert Spot-Check:** A TARA analyst reviews at least 20 random examples across EN and JA for technical accuracy, plausible ratings, and sensible catalog citations.

### Model & Adapter Review Checklist
- [ ] **Model Weight License:** Base model license is Apache-2.0 or MIT and recorded accurately in `ProviderConfig.model_license`.
- [ ] **Reproducibility:** Exact base model revision, dataset script commit, seed, hyperparameters, and validation loss curve are recorded in `tools/assist-model/RESULTS.md`.
- [ ] **Base vs. LoRA Ablation:** Adapter demonstrably beats or matches the untuned base model on held-out metrics without regressing JSON validity or citation grounding.
- [ ] **Security & Privacy Boundary:** Model serves locally or on the internal `backend` Docker network (`data_leaves_company = false`), cannot reach the internet, cannot bypass `AiGateway` schema/citation checks, and outputs land only in suggestion branches with `Provenance::Ai`.

---

## 8. Guideline to Verify and Evaluate Models

Model promotion follows a strict **4-tier verification gate**. A model may not
be enabled for a feature on `Restricted` projects until Tiers 1–3 pass and Tier 4
is signed off.

### Tier 1 — Automated Data & Verifier Unit Checks
```bash
python3 tools/assist-model/build_dataset.py
python3 -m unittest -v tools/assist-model/test_assist_kit.py
cargo test --manifest-path tools/aegis-ai/Cargo.toml
```
- Must pass `100%` with `0` golden leakage and `0` verifier errors.

### Tier 2 — `aegis-golden` Regression Gate (`AI-06`)
```bash
AEGIS_AI_API_KEY=<key of the model server> cargo run --locked -p aegis-server --bin aegis-golden -- \
  --mode live --url http://127.0.0.1:8080 --provider-id assist-model --model <alias> \
  --gate-file <AEGIS_STATE_DIR>/ai_golden_gate.json
```
The run asks every question of suite 2 through the real gateway and writes the approvals the
server reads for every question, so they count without a restart. Suite 1.0.0 (`--suite 1.0.0 --mode answers-file`, answers from
`eval_golden_mlx.py`) stays for comparison only.
- Thresholds of suite 2, with the number of cases behind them:
  - open threats, damage drafts, rating reasons, summary, translation (53 cases): `990` for
    recall and precision, and for ratings where a feature has them. These features keep facts
    of the engine, so nearly every fact must be there.
  - missed threats and missed damages (16 cases each): `650` of the hidden parts come back.
  - missed attack paths (16 cases): `950`, a usable new path for almost every tree.
  - `unresolved_citations == 0` everywhere (hard zero, never relaxed).
- Promotion is gated per `(feature, prompt_version, model)`: any change to
  prompt or weights requires a fresh passing run.

### Tier 3 — Gateway, Security & Workspace CI Gates
```bash
scripts/ci.sh
scripts/deny.sh
POSTGRES_PASSWORD=test AEGIS_OIDC_ISSUER=https://idp.example \
  AEGIS_OIDC_AUDIENCE=aegis AEGIS_PUBLIC_URL=https://aegis.example \
  docker compose -f deploy/compose.yaml -f deploy/compose.assist.yaml config
```
- Confirms `AiGateway` enforces `data_leaves_company = false` on `Restricted`
  projects, blocks unverified `(feature, prompt, model)` versions with
  `GoldenGateBlocked`, and keeps license/advisory checks green.

### Tier 4 — Human TARA Analyst Review & Production Telemetry
- Analyst inspects side-by-side base vs. LoRA outputs on realistic non-golden
  projects across EN and JA.
- After controlled enablement, monitor `AiAuditLog` accept rate, edit rate,
  rejection reasons, and latency; any drop in accept rate triggers a new golden
  case and a Tier 1–3 regression cycle.
