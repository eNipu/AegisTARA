#!/usr/bin/env python3
"""What a model scores when it decides the facts itself, without the engine.

This is the comparison figure for `aegis-golden --mode live`, where the engine
decides the facts and the model only writes the wording. It asks an
OpenAI-compatible server three questions about the six industry examples, with
the answer constrained to the methodology's own vocabulary:

  threats            which (asset, category) pairs, from the asset names only
  threats+properties the same, with each asset's declared properties
  impacts            the level of each impact the example's author rated

Usage: model_only_baseline.py [--url http://127.0.0.1:8080] [--model name]
"""

import argparse
import json
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
EXAMPLES = sorted((ROOT / "crates/aegis-client/src/examples").glob("*.json"))
PACKS = ROOT / "crates/aegis-model/packs"


def ask(url, model, system, user, schema):
    body = {
        "model": model,
        "temperature": 0,
        "max_tokens": 2048,
        "messages": [{"role": "system", "content": system}, {"role": "user", "content": user}],
        "response_format": {
            "type": "json_schema",
            "json_schema": {"name": "answer", "strict": True, "schema": schema},
        },
    }
    request = urllib.request.Request(
        f"{url}/v1/chat/completions",
        json.dumps(body).encode(),
        {"content-type": "application/json", "authorization": "Bearer local"},
    )
    with urllib.request.urlopen(request, timeout=300) as reply:
        return json.loads(json.load(reply)["choices"][0]["message"]["content"])


def obj(properties):
    return {
        "type": "object",
        "properties": properties,
        "required": list(properties),
        "additionalProperties": False,
    }


def threats(call, example, pack, with_properties):
    names = {a["name"]: a for a in example["assets"]}
    categories = [c["key"] for c in pack["threat_categories"]]
    lines = [
        f"- {n}" + (f" (must keep: {', '.join(a['properties'])})" if with_properties else "")
        for n, a in names.items()
    ]
    # A yes or no for every pair: an open list lets a small model repeat itself
    # until it runs out of tokens.
    grid = obj({n: obj({c: {"type": "boolean"} for c in categories}) for n in names})
    answer = call(
        "You are a TARA analyst. For each asset, answer true for every threat category "
        "that needs its own threat scenario and false for the rest.",
        f"Item: {example['item']}\n\nAssets:\n" + "\n".join(lines),
        grid,
    )
    got = {(n, c) for n, row in answer.items() for c, yes in row.items() if yes}
    by_key = {a["key"]: a["name"] for a in example["assets"]}
    want = {(by_key[t["asset"]], t["category"]) for t in example["threats"]}
    return len(got & want), len(want), len(got)


def impacts(call, example, pack):
    right = total = 0
    for damage in example["damages"]:
        rated = dict(map(tuple, damage["impacts"]))
        levels = {
            c["key"]: [level["key"] for level in c["levels"]]
            for c in pack["impact_categories"]
            if c["key"] in rated
        }
        answer = call(
            "You are a TARA analyst. Rate the impact of the damage scenario in each category.",
            f"Item: {example['item']}\n\nDamage scenario: {damage['name']}\n{damage.get('why', '')}",
            obj({key: {"type": "string", "enum": values} for key, values in levels.items()}),
        )
        right += sum(answer[key] == level for key, level in rated.items())
        total += len(rated)
    return right, total


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--url", default="http://127.0.0.1:8080")
    parser.add_argument("--model", default="local")
    args = parser.parse_args()

    def call(system, user, schema):
        return ask(args.url, args.model, system, user, schema)

    def measure(path):
        example = json.loads(path.read_text(encoding="utf-8"))
        pack = json.loads((PACKS / f"{example['methodology']}.json").read_text(encoding="utf-8"))
        pack = pack["methodology"]
        return (
            threats(call, example, pack, False),
            threats(call, example, pack, True),
            impacts(call, example, pack),
        )

    with ThreadPoolExecutor(4) as pool:
        plain, declared, rated = (
            [sum(column) for column in zip(*rows)] for rows in zip(*pool.map(measure, EXAMPLES))
        )
    for name, (hit, want, got) in (("threats", plain), ("threats+properties", declared)):
        print(f"{name:19} recall {hit}/{want} = {hit / want:.3f}  precision {hit}/{got} = {hit / max(got, 1):.3f}")
    print(f"{'impacts':19} agreement {rated[0]}/{rated[1]} = {rated[0] / rated[1]:.3f}")


if __name__ == "__main__":
    main()
