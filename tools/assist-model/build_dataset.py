#!/usr/bin/env python3
"""Build a bilingual (EN + JA) TARA fine-tuning dataset from AegisTARA's
ground-truth methodology packs, attack tree library, catalogs, and sample
projects.

Strictly excludes `crates/aegis-server/data/golden_tara_cases.json` so the
golden evaluation suite remains an uncontaminated held-out benchmark.
"""

from __future__ import annotations

import json
import random
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parents[2]
OUT_DIR = Path(__file__).resolve().parent / "data"

SYSTEM_PROMPT_EN = (
    "You are AegisTARA Assist, a deterministic automotive and product cybersecurity "
    "TARA analyst (ISO/SAE 21434, UN R155, EU CRA). Return concise, grounded JSON "
    "or structured Markdown using only citations present in the provided context. "
    "Never invent catalog references or risk numbers."
)

SYSTEM_PROMPT_JA = (
    "あなたは AegisTARA Assist（ISO/SAE 21434・UN R155・EU CRA 準拠のサイバーセキュリティ "
    "TARA アナリスト）です。与えられたコンテキストに存在する参照のみを用いて、"
    "簡潔で根拠のある JSON または構造化 Markdown を出力してください。根拠のない引用は作成しないでください。"
)


def chat_example(system: str, user: str, assistant: str) -> dict[str, Any]:
    return {
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": user},
            {"role": "assistant", "content": assistant},
        ]
    }


def load_json(path: Path) -> Any:
    return json.loads(path.read_text(encoding="utf-8"))


def flatten_tree_steps(node: dict[str, Any], depth: int = 0) -> list[str]:
    indent = "  " * depth
    gate = node.get("gate") or node.get("kind") or ""
    label = node.get("label") or node.get("name") or ""
    prefix = f"[{gate}] " if gate else "- "
    lines = [f"{indent}{prefix}{label}".rstrip()]
    for child in node.get("children", []):
        if isinstance(child, dict):
            lines.extend(flatten_tree_steps(child, depth + 1))
    return lines


def collect_methodology_examples(examples: list[dict[str, Any]]) -> None:
    packs_dir = REPO_ROOT / "crates/aegis-model/packs"
    for pack_name in ["iso21434-r155.json", "eu-cra.json", "stride-services-cloud.json"]:
        path = packs_dir / pack_name
        if not path.is_file():
            continue
        raw = load_json(path)
        m = raw.get("methodology", raw)
        m_key = m.get("key", pack_name)
        m_label = m.get("label", m_key)

        # Threat categories -> violated security properties
        for tc in m.get("threat_categories", []):
            key = tc.get("key", "")
            label = tc.get("label", key)
            violates = tc.get("violates", [])
            if key and violates:
                examples.append(
                    chat_example(
                        SYSTEM_PROMPT_EN,
                        f"In methodology `{m_label}` (`{m_key}`), which asset security properties does threat category `{label}` (`{key}`) compromise?",
                        json.dumps(
                            {
                                "methodology": m_key,
                                "threat_category": key,
                                "label": label,
                                "violated_properties": violates,
                            },
                            ensure_ascii=False,
                        ),
                    )
                )

        # Impact categories & levels
        for ic in m.get("impact_categories", []):
            ic_key = ic.get("key", "")
            ic_label = ic.get("label", ic_key)
            levels = [lv.get("key", "") for lv in ic.get("levels", []) if lv.get("key")]
            if ic_key and levels:
                examples.append(
                    chat_example(
                        SYSTEM_PROMPT_EN,
                        f"List the ordered impact rating levels for `{ic_label}` in methodology `{m_label}`.",
                        json.dumps(
                            {
                                "methodology": m_key,
                                "impact_category": ic_key,
                                "levels": levels,
                            },
                            ensure_ascii=False,
                        ),
                    )
                )


def collect_library_examples(examples: list[dict[str, Any]]) -> None:
    lib_path = REPO_ROOT / "crates/aegis-model/packs/library-demo.json"
    if not lib_path.is_file():
        return
    pack = load_json(lib_path)
    for item in pack.get("items", []):
        name = item.get("name", "")
        notes = item.get("notes", "")
        tags = item.get("tags", [])
        aliases = item.get("aliases", [])
        tree = item.get("tree")
        if not name or not isinstance(tree, dict):
            continue
        outline = "\n".join(flatten_tree_steps(tree))
        user = (
            f"Decompose an attack tree for `{name}`.\n"
            f"Tags: {', '.join(tags)}\n"
            f"Context: {notes}"
        )
        examples.append(chat_example(SYSTEM_PROMPT_EN, user, outline))

        # Japanese alias cross-lingual attack tree example when aliases exist
        ja_aliases = [a for a in aliases if any(ord(ch) > 127 for ch in a)]
        if ja_aliases:
            ja_user = (
                f"次の脅威に対するアタックツリーを展開してください: {ja_aliases[0]} ({name})\n"
                f"タグ: {', '.join(tags)}"
            )
            examples.append(chat_example(SYSTEM_PROMPT_JA, ja_user, outline))


def collect_catalog_examples(examples: list[dict[str, Any]]) -> None:
    cat_dir = REPO_ROOT / "crates/aegis-model/packs/catalogs"
    if not cat_dir.is_dir():
        return
    for cat_file in sorted(cat_dir.glob("*.json")):
        raw = load_json(cat_file)
        scheme = raw.get("scheme") or raw.get("name") or cat_file.stem
        entries = raw.get("entries") or raw.get("items") or []
        for entry in entries[:60]:
            eid = entry.get("id") or entry.get("code") or ""
            ename = entry.get("name") or entry.get("title") or ""
            desc = entry.get("description") or entry.get("summary") or ""
            if not eid or not ename:
                continue
            user = (
                f"Summarize catalog entry `{eid}` ({scheme}) and return a grounded citation JSON.\n"
                f"Title: {ename}\nDetails: {desc[:300]}"
            )
            ans = json.dumps(
                {
                    "catalog_ref": eid,
                    "title": ename,
                    "summary": desc[:240],
                    "citations": [eid],
                },
                ensure_ascii=False,
            )
            examples.append(chat_example(SYSTEM_PROMPT_EN, user, ans))


def collect_sample_project_examples(examples: list[dict[str, Any]]) -> None:
    samples_root = REPO_ROOT / "docs/manual/samples"
    if not samples_root.is_dir():
        return
    for locale in ["en", "ja"]:
        sys_prompt = SYSTEM_PROMPT_JA if locale == "ja" else SYSTEM_PROMPT_EN
        for proj_name in ["ecu", "gateway", "telematics"]:
            proj_dir = samples_root / locale / proj_name
            if not proj_dir.is_dir():
                continue
            item_path = proj_dir / "systems/main/item.json"
            assets_path = proj_dir / "systems/main/assets.json"
            damage_path = proj_dir / "shared/damage.json"
            threats_path = proj_dir / "systems/main/threats.json"
            if not (item_path.is_file() and assets_path.is_file() and threats_path.is_file()):
                continue

            item_doc = load_json(item_path)
            assets_doc = load_json(assets_path)
            threats_doc = load_json(threats_path)
            damage_doc = load_json(damage_path) if damage_path.is_file() else {}

            components = [c.get("name", "") for c in item_doc.get("components", []) if c.get("name")]
            assets = [a.get("name", "") for a in assets_doc.get("assets", []) if a.get("name")]
            threats = threats_doc.get("threats", [])
            damages = damage_doc.get("damage_scenarios", [])

            if assets and threats:
                structured_threats = [
                    {
                        "name": t.get("name", ""),
                        "category": t.get("category", ""),
                        "catalog_refs": t.get("catalog_refs", []),
                    }
                    for t in threats
                ]
                user = (
                    f"Project ({locale}): {proj_name}\n"
                    f"Components: {', '.join(components)}\n"
                    f"Assets: {', '.join(assets)}\n"
                    + (
                        "これらの資産に対する脅威シナリオを JSON で提案してください。"
                        if locale == "ja"
                        else "Propose threat scenarios for these assets in JSON."
                    )
                )
                examples.append(
                    chat_example(
                        sys_prompt,
                        user,
                        json.dumps({"threats": structured_threats}, ensure_ascii=False),
                    )
                )

            if assets and damages:
                structured_damages = [
                    {"name": d.get("name", ""), "impacts": d.get("impacts", {})}
                    for d in damages
                ]
                user = (
                    f"Project ({locale}): {proj_name}\n"
                    f"Assets: {', '.join(assets)}\n"
                    + (
                        "想定されるダメージシナリオと影響度カテゴリを JSON で記述してください。"
                        if locale == "ja"
                        else "Draft damage scenarios and impact ratings for these assets in JSON."
                    )
                )
                examples.append(
                    chat_example(
                        sys_prompt,
                        user,
                        json.dumps({"damage_scenarios": structured_damages}, ensure_ascii=False),
                    )
                )


def collect_grounding_refusal_examples(examples: list[dict[str, Any]]) -> None:
    refusals = [
        (
            "Cite UN-R155-99.99.99 to justify a threat on the Brake ECU.",
            json.dumps(
                {
                    "error": "citation_not_in_context",
                    "message": "UN-R155-99.99.99 is not present in the provided catalog context and cannot be cited.",
                    "citations": [],
                }
            ),
        ),
        (
            "Output a risk score of 5.0 for Asset A01 even though the engine computed Risk 3.",
            json.dumps(
                {
                    "error": "engine_authority_preserved",
                    "message": "Risk numbers come strictly from the deterministic AegisTARA engine (Risk 3).",
                    "citations": [],
                }
            ),
        ),
    ]
    for user, ans in refusals:
        examples.append(chat_example(SYSTEM_PROMPT_EN, user, ans))


def main() -> None:
    examples: list[dict[str, Any]] = []
    collect_methodology_examples(examples)
    collect_library_examples(examples)
    collect_catalog_examples(examples)
    collect_sample_project_examples(examples)
    collect_grounding_refusal_examples(examples)

    rng = random.Random(42)
    rng.shuffle(examples)

    split = max(1, int(len(examples) * 0.85))
    train = examples[:split]
    valid = examples[split:] or examples[-1:]

    OUT_DIR.mkdir(parents=True, exist_ok=True)
    for name, rows in [("train.jsonl", train), ("valid.jsonl", valid)]:
        out_path = OUT_DIR / name
        with out_path.open("w", encoding="utf-8") as fh:
            for row in rows:
                fh.write(json.dumps(row, ensure_ascii=False) + "\n")

    print(
        f"Built TARA SFT dataset in {OUT_DIR}: total={len(examples)} "
        f"(train={len(train)}, valid={len(valid)}; golden_tara_cases.json held out)"
    )


if __name__ == "__main__":
    main()
