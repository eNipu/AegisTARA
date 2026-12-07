#!/usr/bin/env python3
"""Run a base or MLX LoRA model against AegisTARA's held-out golden suite
(`crates/aegis-server/data/golden_tara_cases.json`) and write an answers JSON
file compatible with `aegis-golden --mode answers-file`.

Supports `--prompt-version v1` (baseline) and `--prompt-version v2` (gateway
schema + canonical `<Subject / Category>` key format and per-feature rating
vocabularies, with zero golden-case hints).
"""

from __future__ import annotations

import argparse
import inspect
import json
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parents[2]
DEFAULT_SUITE = REPO_ROOT / "crates/aegis-server/data/golden_tara_cases.json"

SYSTEM_PROMPT_V1 = (
    "You are AegisTARA Assist. Reply ONLY with valid JSON: "
    '{"items":[{"key":"...","rating":"..."}],"citations":["..."]}. '
    "Use ONLY citations from the allowed list. /no_think"
)

SYSTEM_PROMPT_V2 = (
    "You are AegisTARA Assist, a deterministic cybersecurity TARA analyst "
    "(ISO/SAE 21434, UN R155, EU CRA). "
    "Reply ONLY with raw valid JSON matching:\n"
    '{"items":[{"key":"<Subject / Category>","rating":"<level>"}],"citations":["<allowed-id>"]}\n'
    "Rules:\n"
    "- Never output prose, markdown fences, or explanations outside the JSON object.\n"
    '- Every item key MUST use the exact "<Subject / Category>" format with " / " separator.\n'
    '- Every item "key" in the array MUST be distinct (never repeat an item).\n'
    '- NEVER place catalog IDs (e.g. UN-R155-*, CAPEC-*, CRA-*, ISO-*) inside item "key".\n'
    '- Every entry in "citations" MUST come verbatim from "Allowed citations"; never invent citations.\n'
    "- Follow the feature-specific format and rating vocabulary given in the user message.\n"
    "/no_think"
)

FEATURE_GUIDANCE_V2: dict[str, str] = {
    "threat_suggestions": (
        'Task: Propose the 3 highest-risk threat scenarios. Format each key as '
        '"<Concise Asset or Interface / Threat Category>" using canonical categories '
        "(Spoofing, Tampering, Repudiation, Information Disclosure, Denial of Service, "
        "Elevation of Privilege, or Rollback Downgrade). "
        "Rating must be one of: low, medium, high."
    ),
    "damage_writer": (
        'Task: Propose 3 key damage scenarios. Format each key as '
        '"<Concise Harm or Asset Impact / Impact Category>" using one of: '
        "Safety Loss, Financial Loss, Operational Disruption, Privacy Loss. "
        "Rating must be one of: negligible, moderate, major, severe."
    ),
    "rating_rationale": (
        "Task: Extract ONLY the ISO/IEC 18045 (ISO 21434 Annex G) attack potential factors "
        'explicitly evidenced in Context (do not invent unmentioned factors). Format each key as "<Factor / Level>" '
        "using canonical factors and levels (Elapsed Time / Days|Weeks|Months; "
        "Expertise / Layman|Proficient|Expert; "
        "Knowledge of Item / Public|Restricted|Confidential; "
        "Window of Opportunity / Unlimited|Easy|Moderate|Difficult; "
        "Equipment / Standard|Specialized|Bespoke). "
        "Rating is the resulting feasibility level (high effort like Months/Expert/Specialized -> low or very_low; low effort like Days/Layman/Standard -> high): very_low, low, medium, high."
    ),
}

VALID_RATINGS_BY_FEATURE: dict[str, set[str]] = {
    "threat_suggestions": {"low", "medium", "high"},
    "damage_writer": {"negligible", "moderate", "major", "severe"},
    "rating_rationale": {"very_low", "low", "medium", "high"},
}


def build_messages(case: dict[str, Any], prompt_version: str = "v2") -> list[dict[str, str]]:
    citable = sorted(case["case"].get("citable", []))
    if prompt_version == "v1":
        return [
            {"role": "system", "content": SYSTEM_PROMPT_V1},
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
    if prompt_version == "v2":
        guidance = FEATURE_GUIDANCE_V2.get(
            case["feature"],
            'Task: Return concise "<Subject / Category>" items with canonical ratings.',
        )
        return [
            {"role": "system", "content": SYSTEM_PROMPT_V2},
            {
                "role": "user",
                "content": (
                    f"Feature: {case['feature']}\n"
                    f"Domain: {case['domain']}\n"
                    f"{guidance}\n"
                    f"Context: {case['prompt_context']}\n"
                    f"Allowed citations: {', '.join(citable)}"
                ),
            },
        ]
    raise ValueError(f"Unsupported prompt version: {prompt_version}")


def normalize_answer(parsed: dict[str, Any]) -> dict[str, Any]:
    raw_items = parsed.get("items", [])
    items: list[dict[str, Any]] = []
    if isinstance(raw_items, list):
        for entry in raw_items:
            if not isinstance(entry, dict) or "key" not in entry or entry["key"] is None:
                continue
            item: dict[str, Any] = {"key": str(entry["key"]).strip()}
            if entry.get("rating") is not None:
                item["rating"] = str(entry["rating"]).strip().lower()
            items.append(item)
    raw_citations = parsed.get("citations", [])
    citations: list[str] = []
    if isinstance(raw_citations, list):
        citations = [str(c).strip() for c in raw_citations if c is not None and str(c).strip()]
    return {"items": items, "citations": citations}


def parse_json_response(raw: str) -> tuple[dict[str, Any], bool]:
    """Parse raw model text into a normalized golden Answer dict and a valid-JSON flag."""
    text = raw.strip()
    if "</think>" in text:
        text = text.split("</think>", 1)[1].strip()
    if "```json" in text:
        text = text.split("```json", 1)[1].split("```", 1)[0].strip()
    elif "```" in text:
        text = text.split("```", 1)[1].split("```", 1)[0].strip()

    candidates = [text]
    start = text.find("{")
    end = text.rfind("}")
    if start != -1 and end > start:
        candidates.append(text[start : end + 1])

    for candidate in candidates:
        try:
            parsed = json.loads(candidate)
            if isinstance(parsed, dict) and isinstance(parsed.get("items"), list):
                return normalize_answer(parsed), True
        except json.JSONDecodeError:
            continue
    return {"items": [], "citations": []}, False


def summarize_diagnostics(
    suite: dict[str, Any],
    answers: dict[str, dict[str, Any]],
    valid_json_flags: dict[str, bool],
) -> dict[str, Any]:
    total_cases = len(suite["cases"])
    valid_json_cases = sum(1 for cid in valid_json_flags if valid_json_flags[cid])
    total_items = 0
    slash_formatted_items = 0
    valid_rating_items = 0
    total_citations = 0
    unresolved_citations = 0

    for case in suite["cases"]:
        cid = case["id"]
        ans = answers.get(cid, {"items": [], "citations": []})
        valid_ratings = VALID_RATINGS_BY_FEATURE.get(case["feature"], set())
        allowed_cites = {c.strip().lower() for c in case["case"].get("citable", [])}

        for it in ans.get("items", []):
            total_items += 1
            key = str(it.get("key", ""))
            if " / " in key and not key.lower().startswith(("un-r155-", "capec-", "cra-", "iso-")):
                slash_formatted_items += 1
            rating = str(it.get("rating", "")).strip().lower()
            if not valid_ratings or rating in valid_ratings:
                valid_rating_items += 1

        for cite in ans.get("citations", []):
            total_citations += 1
            if cite.strip().lower() not in allowed_cites:
                unresolved_citations += 1

    return {
        "valid_json_cases": f"{valid_json_cases}/{total_cases}",
        "total_items": total_items,
        "slash_formatted_items": f"{slash_formatted_items}/{total_items}",
        "valid_rating_items": f"{valid_rating_items}/{total_items}",
        "total_citations": total_citations,
        "unresolved_citations": unresolved_citations,
    }


def _generate_greedy(generate_fn: Any, model: Any, tokenizer: Any, prompt: str, max_tokens: int) -> str:
    """Invoke `mlx_lm.generate` with deterministic greedy decoding (temp=0.0)."""
    sig = inspect.signature(generate_fn)
    kwargs: dict[str, Any] = {"prompt": prompt, "max_tokens": max_tokens}
    if "sampler" in sig.parameters:
        try:
            from mlx_lm.sample_utils import make_sampler

            kwargs["sampler"] = make_sampler(temp=0.0)
        except Exception:
            pass
    elif "temp" in sig.parameters:
        kwargs["temp"] = 0.0
    return generate_fn(model, tokenizer, **kwargs)


def main() -> None:
    from mlx_lm import generate, load

    parser = argparse.ArgumentParser()
    parser.add_argument("--model", default="mlx-community/Qwen3-1.7B-4bit")
    parser.add_argument(
        "--adapter-path",
        default=str(Path(__file__).resolve().parent / "adapters/aegis-tara-lora"),
    )
    parser.add_argument("--prompt-version", choices=["v1", "v2"], default="v2")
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
    valid_json_flags: dict[str, bool] = {}
    for case in suite["cases"]:
        prompt_messages = build_messages(case, prompt_version=args.prompt_version)
        prompt = tokenizer.apply_chat_template(
            prompt_messages, tokenize=False, add_generation_prompt=True
        )
        raw = _generate_greedy(generate, model, tokenizer, prompt, args.max_tokens)
        parsed, is_valid = parse_json_response(raw)
        valid_json_flags[case["id"]] = is_valid
        answers[case["id"]] = {
            "items": parsed.get("items", []),
            "citations": parsed.get("citations", []),
        }
        print(f"[{case['id']}] -> {json.dumps(answers[case['id']], ensure_ascii=False)}")

    diag = summarize_diagnostics(suite, answers, valid_json_flags)
    print(f"Diagnostics ({args.prompt_version}): {json.dumps(diag, ensure_ascii=False)}")

    out_path = Path(args.out)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(json.dumps(answers, indent=2, ensure_ascii=False), encoding="utf-8")
    print(f"Wrote golden answers to {out_path}")


if __name__ == "__main__":
    main()
