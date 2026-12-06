#!/usr/bin/env python3
"""Run a trained MLX LoRA adapter against AegisTARA's held-out golden suite
(`crates/aegis-server/data/golden_tara_cases.json`) and write an answers JSON
file compatible with `aegis-golden --mode answers-file`.
"""

from __future__ import annotations

import argparse
import json
from pathlib import Path
from typing import Any

from mlx_lm import generate, load

REPO_ROOT = Path(__file__).resolve().parents[2]
DEFAULT_SUITE = REPO_ROOT / "crates/aegis-server/data/golden_tara_cases.json"


def normalize_answer(parsed: dict[str, Any]) -> dict[str, Any]:
    raw_items = parsed.get("items", [])
    items: list[dict[str, Any]] = []
    if isinstance(raw_items, list):
        for entry in raw_items:
            if not isinstance(entry, dict) or "key" not in entry or entry["key"] is None:
                continue
            item: dict[str, Any] = {"key": str(entry["key"])}
            if entry.get("rating") is not None:
                item["rating"] = str(entry["rating"])
            items.append(item)
    raw_citations = parsed.get("citations", [])
    citations: list[str] = []
    if isinstance(raw_citations, list):
        citations = [str(c) for c in raw_citations if c is not None]
    return {"items": items, "citations": citations}


def parse_json_response(raw: str) -> dict[str, Any]:
    text = raw.strip()
    if "</think>" in text:
        text = text.split("</think>", 1)[1].strip()
    if "```json" in text:
        text = text.split("```json", 1)[1].split("```", 1)[0].strip()
    elif "```" in text:
        text = text.split("```", 1)[1].split("```", 1)[0].strip()
    try:
        parsed = json.loads(text)
        if isinstance(parsed, dict):
            return normalize_answer(parsed)
    except json.JSONDecodeError:
        pass
    return {"items": [], "citations": []}


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--model", default="mlx-community/Qwen3-1.7B-4bit")
    parser.add_argument(
        "--adapter-path",
        default=str(Path(__file__).resolve().parent / "adapters/aegis-tara-lora"),
    )
    parser.add_argument("--suite", default=str(DEFAULT_SUITE))
    parser.add_argument(
        "--out",
        default=str(Path(__file__).resolve().parent / "data/golden_answers.json"),
    )
    parser.add_argument("--max-tokens", type=int, default=384)
    args = parser.parse_args()

    suite = json.loads(Path(args.suite).read_text(encoding="utf-8"))
    if args.adapter_path:
        model, tokenizer = load(args.model, adapter_path=args.adapter_path)
    else:
        model, tokenizer = load(args.model)

    answers: dict[str, Any] = {}
    for case in suite["cases"]:
        citable = sorted(case["case"].get("citable", []))
        prompt_messages = [
            {
                "role": "system",
                "content": (
                    "You are AegisTARA Assist. Reply ONLY with valid JSON: "
                    '{"items":[{"key":"...","rating":"..."}],"citations":["..."]}. '
                    "Use ONLY citations from the allowed list. /no_think"
                ),
            },
            {
                "role": "user",
                "content": (
                    f"Feature: {case['feature']}\n"
                    f"Domain: {case['domain']}\n"
                    f"Context: {case['prompt_context']}\n"
                    f"Allowed citations: {', '.join(citable)}"
                ),
            },
        ]
        prompt = tokenizer.apply_chat_template(
            prompt_messages, tokenize=False, add_generation_prompt=True
        )
        raw = generate(model, tokenizer, prompt=prompt, max_tokens=args.max_tokens)
        parsed = parse_json_response(raw)
        answers[case["id"]] = {
            "items": parsed.get("items", []),
            "citations": parsed.get("citations", []),
        }
        print(f"[{case['id']}] -> {json.dumps(answers[case['id']], ensure_ascii=False)}")

    out_path = Path(args.out)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(json.dumps(answers, indent=2, ensure_ascii=False), encoding="utf-8")
    print(f"Wrote golden answers to {out_path}")


if __name__ == "__main__":
    main()
