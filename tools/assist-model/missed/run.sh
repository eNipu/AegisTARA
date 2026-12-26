#!/usr/bin/env bash
# run.sh <model.gguf> <suite.json> <drafts.json> [llama-server options]
# Asks a local model every question of a suite through the project's own gateway.
set -euo pipefail
model=$1 suite=$2 drafts=$3
shift 3
port=${PORT:-18091}
golden=${AEGIS_GOLDEN:-$(cd "$(dirname "$0")/../../.." && pwd)/target/debug/aegis-golden}

llama-server -m "$model" --host 127.0.0.1 --port "$port" -c 24576 -np 4 --jinja --reasoning-budget 0 "$@" >"$drafts.server.log" 2>&1 &
server=$!
trap 'kill "$server" 2>/dev/null' EXIT
until curl -sf "http://127.0.0.1:$port/health" >/dev/null; do
  kill -0 "$server" 2>/dev/null || { tail -5 "$drafts.server.log"; exit 1; }
  sleep 0.5
done
# Exit code 1 only says that the run did not reach the gate's thresholds.
"$golden" --suite "$suite" --mode live --url "http://127.0.0.1:$port" --model local --drafts "$drafts" >/dev/null || [ $? -eq 1 ]
