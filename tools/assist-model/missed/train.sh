#!/usr/bin/env bash
# train.sh <rows dir> <out dir>: tunes a small model on practice rows (Apple Silicon)
# and writes one GGUF file that llama-server can serve.
set -euo pipefail
rows=$1 out=$2
mkdir -p "$out"
model=${MODEL:-mlx-community/Qwen3-4B-4bit}
llama=${LLAMA_CPP:?folder of a llama.cpp checkout, for convert_hf_to_gguf.py}

uv run --with mlx-lm python -m mlx_lm lora --model "$model" --train --data "$rows" --adapter-path "$out/adapter" \
  --mask-prompt --iters "${ITERS:-600}" --batch-size 1 --num-layers "${LAYERS:-16}" --learning-rate "${LR:-1e-4}" \
  --max-seq-length 8192 --grad-checkpoint --steps-per-report 20 --steps-per-eval 100 --val-batches -1 --save-every 100 | tee "$out/train.log"
# The step that does best on the products held back, not the last one: with a
# few hundred rows the model soon only memorizes them.
best=$(tr -d '\033' <"$out/train.log" | sed 's/\[[0-9;]*m//g' | awk '$2 == "val" && $1 > 1 && (!low || $3 < low) { low = $3; step = $1 } END { printf "%07d", step }')
echo "using step $best"
cp "$out/adapter/${best}_adapters.safetensors" "$out/adapter/adapters.safetensors"
uv run --with mlx-lm python -m mlx_lm fuse --model "$model" --adapter-path "$out/adapter" --save-path "$out/fused" --dequantize
uv run --with torch --with transformers --with sentencepiece --with gguf python "$llama/convert_hf_to_gguf.py" "$out/fused" --outfile "$out/f16.gguf" --outtype f16
llama-quantize "$out/f16.gguf" "$out/model.gguf" "${QUANT:-Q4_K_M}"
rm -r "$out/fused" "$out/f16.gguf"
