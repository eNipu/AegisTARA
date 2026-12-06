# AegisTARA Local Small Model & LoRA Adapter Kit (`098-assist-model`, D12)

This kit builds a bilingual (English + Japanese) TARA supervised fine-tuning
(SFT) dataset directly from AegisTARA's ground-truth packs, catalogs, and sample
projects, trains a 4-bit QLoRA adapter on limited memory (Apple Silicon MLX),
and serves it locally behind `aegis-server`'s OpenAI-compatible `AiGateway`
(`data_leaves_company = false`).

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
# 1. Build bilingual EN+JA TARA dataset (keeps golden_tara_cases.json held out)
python3 tools/assist-model/build_dataset.py

# 2. Train 4-bit QLoRA adapter (~1.3 GB RAM for Qwen3-1.7B-4bit; set MODEL=mlx-community/Qwen3-4B-4bit for 4B)
bash tools/assist-model/train_mlx_lora.sh

# 3. Serve locally behind AegisTARA's OpenAI-compatible AiGateway (no cloud egress)
uv run --with mlx-lm python -m mlx_lm server \
  --model mlx-community/Qwen3-1.7B-4bit \
  --adapter-path tools/assist-model/adapters/aegis-tara-lora \
  --host 127.0.0.1 --port 8080

# 4. Evaluate on the held-out golden suite and gate with aegis-golden
uv run --with mlx-lm python tools/assist-model/eval_golden_mlx.py
cargo run -p aegis-server --bin aegis-golden -- \
  --suite builtin --prompt v1 --model qwen3-1.7b-tara-lora \
  --mode answers-file --answers tools/assist-model/data/golden_answers.json
```
