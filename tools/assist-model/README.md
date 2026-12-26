# AegisTARA Local Small Model & LoRA Adapter Kit (`098-assist-model`, D12)

This kit builds a bilingual (English + Japanese) TARA supervised fine-tuning
(SFT) dataset directly from AegisTARA's ground-truth packs, catalogs, and sample
projects, trains a 4-bit QLoRA adapter on limited memory (Apple Silicon MLX),
and serves it locally behind `aegis-server`'s OpenAI-compatible `AiGateway`
(`data_leaves_company = false`).

> **Which kit?** The scripts in this folder train and test the older answer shape
> (`{"items":[{"key","rating"}],"citations"}`, suite 1.0.0). The server no longer asks for that
> shape, so an adapter trained here fails its checks. The practice data, training and test for what
> the app asks today (missed threats, damage scenarios and attack paths, and reasons for the
> analyst's own entries) are in [`missed/`](missed/README.md); its prompts come from the server
> itself. The measured choice of model is at the top of [RESULTS.md](RESULTS.md).

## Recommended Apache-2.0 / MIT Small Open-Weight Models (D12)

| Model | License | Params | 4-bit RAM (Weights + 8K KV) | Strengths for AegisTARA |
|---|---|---:|---:|---|
| **Qwen3-4B** / **Qwen3.5-4B** *(Best Overall)* | Apache-2.0 | 4B | ~3.0–3.5 GB | Best EN + JA fluency, native tool/JSON adherence, `/think` & `/no_think` toggle; Qwen3.5-4B adds native vision for diagrams |
| **Qwen3-1.7B** *(Ultra-Low RAM Default)* | Apache-2.0 | 1.7B | ~1.3–1.6 GB | Runs comfortably on 8 GB laptops; fast 4-bit MLX LoRA iteration |
| **Gemma 4 E2B / E4B** | Apache-2.0 | 2.3B / 4.5B | ~1.8–3.2 GB | Per-Layer Embeddings (PLE), 128K context, multimodal vision/audio for architecture diagrams |
| **Phi-4-mini** | MIT | 3.8B | ~2.6–3.0 GB | Strict MIT license, 128K context, strong structured JSON & reasoning |
| **Granite-4.0-H-Micro** | Apache-2.0 | 3B | ~2.2 GB | Hybrid Mamba-2/attention keeps KV cache tiny on long TARA reports; ISO/IEC 42001 aligned |
| **Ministral 3 3B** | Apache-2.0 | 3B | ~2.2 GB | Strong function-calling, 256K context, vision support |

## Quick Start (Apple Silicon, Isolated `uv` Environment)

```bash
# 1. Build gateway-aligned bilingual EN+JA TARA dataset (asserts 0 leakage from golden_tara_cases.json)
python3 tools/assist-model/build_dataset.py
python3 -m unittest -v tools/assist-model/test_assist_kit.py

# 2. Train 4-bit QLoRA adapters (~1.3 GB RAM for Qwen3-1.7B-4bit; ~3.2 GB RAM for Qwen3-4B-4bit)
MODEL=mlx-community/Qwen3-4B-4bit \
ADAPTER_DIR=tools/assist-model/adapters/qwen3-4b-tara-lora \
ITERS=60 LR=5e-5 bash tools/assist-model/train_mlx_lora.sh

# 3. Serve locally behind AegisTARA's OpenAI-compatible AiGateway (no cloud egress)
uv run --with mlx-lm python -m mlx_lm server \
  --model mlx-community/Qwen3-4B-4bit \
  --adapter-path tools/assist-model/adapters/qwen3-4b-tara-lora \
  --host 127.0.0.1 --port 8080

# 4. Evaluate base vs. LoRA on the held-out golden suite (prompt v2, greedy temp=0.0) and gate with aegis-golden
uv run --with mlx-lm python tools/assist-model/eval_golden_mlx.py \
  --model mlx-community/Qwen3-4B-4bit --adapter-path "" --prompt-version v2 \
  --out tools/assist-model/data/golden_v2_4b_base.json
uv run --with mlx-lm python tools/assist-model/eval_golden_mlx.py \
  --model mlx-community/Qwen3-4B-4bit \
  --adapter-path tools/assist-model/adapters/qwen3-4b-tara-lora --prompt-version v2 \
  --out tools/assist-model/data/golden_v2_4b_lora.json

cargo run --locked -p aegis-server --bin aegis-golden -- \
  --suite builtin --prompt v2 --model qwen3-4b-base \
  --mode answers-file --answers tools/assist-model/data/golden_v2_4b_base.json
cargo run --locked -p aegis-server --bin aegis-golden -- \
  --suite builtin --prompt v2 --model qwen3-4b-tara-lora \
  --mode answers-file --answers tools/assist-model/data/golden_v2_4b_lora.json
```

See [RESULTS.md](RESULTS.md) for measured base-vs-LoRA `aegis-golden` benchmarks and [docs/ai-model-playbook.md](../../docs/ai-model-playbook.md) for the full data engineering, public-source curation, training, review, and evaluation playbook.

## Containerized Local Deployment (`deploy/Dockerfile.assist-model` + `deploy/compose.assist.yaml`)

For air-gapped or on-premise server deployments, `deploy/Dockerfile.assist-model`
packages a non-root OpenAI-compatible inference server (`POST /v1/chat/completions`
on port `8080`, `HEALTHCHECK` on `/health`) for Apache-2.0 GGUF weights mounted
read-only at `/models`.

Layer `deploy/compose.assist.yaml` over `deploy/compose.yaml`:

```bash
docker compose -f deploy/compose.yaml -f deploy/compose.assist.yaml --env-file deploy/.env up --build
```

- **Network isolation**: `assist-model` attaches **only** to the internal
  `backend` network (`internal: true` in `deploy/compose.yaml`) and exposes no
  host ports, enforcing `data_leaves_company = false` by container network
  isolation.
- **AiGateway provider config**: register `id = "assist-model"`,
  `adapter = OpenAiCompatible`, `model = "qwen3-1.7b-tara-lora"`,
  `data_leaves_company = false`, `model_license = "Apache-2.0"`, and
  `base_url = "http://127.0.0.1:8080"` (local loopback) or
  `"https://assist-model:8080"` (internal TLS proxy). Gate the
  `(feature, prompt, model)` version with `aegis-golden` before enabling it on
  `Restricted` projects.
