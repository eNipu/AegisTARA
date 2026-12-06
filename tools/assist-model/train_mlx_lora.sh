#!/usr/bin/env bash
# Fine-tune a low-memory Apache-2.0 small model into an AegisTARA LoRA adapter
# on Apple Silicon using MLX 4-bit QLoRA (~1.3 GB RAM for Qwen3-1.7B-4bit,
# ~3.2 GB RAM for Qwen3-4B-4bit).
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
MODEL="${MODEL:-mlx-community/Qwen3-1.7B-4bit}"
DATA_DIR="${DATA_DIR:-$SCRIPT_DIR/data}"
ADAPTER_DIR="${ADAPTER_DIR:-$SCRIPT_DIR/adapters/aegis-tara-lora}"
ITERS="${ITERS:-60}"
BATCH_SIZE="${BATCH_SIZE:-2}"
LORA_LAYERS="${LORA_LAYERS:-8}"
LR="${LR:-1e-4}"
MAX_SEQ_LEN="${MAX_SEQ_LEN:-1024}"

if [[ ! -f "$DATA_DIR/train.jsonl" ]]; then
  python3 "$SCRIPT_DIR/build_dataset.py"
fi

mkdir -p "$ADAPTER_DIR"

echo "Training MLX 4-bit LoRA adapter:"
echo "  model:       $MODEL"
echo "  data:        $DATA_DIR"
echo "  adapter_dir: $ADAPTER_DIR"
echo "  iters:       $ITERS  batch_size: $BATCH_SIZE  lora_layers: $LORA_LAYERS"

export HF_HUB_DISABLE_XET="${HF_HUB_DISABLE_XET:-1}"

uv run --with mlx-lm python -m mlx_lm lora \
  --model "$MODEL" \
  --train \
  --data "$DATA_DIR" \
  --adapter-path "$ADAPTER_DIR" \
  --iters "$ITERS" \
  --batch-size "$BATCH_SIZE" \
  --num-layers "$LORA_LAYERS" \
  --learning-rate "$LR" \
  --max-seq-length "$MAX_SEQ_LEN" \
  --grad-checkpoint \
  --steps-per-report 10 \
  --steps-per-eval 20 \
  --save-every "$ITERS"

echo "Adapter saved to: $ADAPTER_DIR"
