#!/usr/bin/env python3
"""How well Gear 1 predicts attack trees it has not seen.

Trains on the generated rows without some trees and tests on those:
`catalog` holds out the valid and test splits (nearly all machine-made MITRE
trees, which share one template), `0`..`5` one sixth of the trees written by
people. "guess" always gives the three most common answers of the training
rows. Run `aegis-ai generate` first. Takes about two minutes on 7 cores.
"""

import collections
import json
import math
import random
import sys
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import train_gear1_scratch as gear1

HEADS = {
    "target_label": "template",
    "target_feasibility": "target_feasibility",
    "target_catalog": "target_catalog",
    "target_node_kind": "target_node_kind",
}
EPOCHS = 20


def run(args: tuple[Path, str]) -> tuple[str, int, int, dict]:
    data, fold = args
    split = {
        name: gear1.load_jsonl(data / "gear1" / f"{name}.jsonl")
        for name in ("train", "valid", "test")
    }
    rows = [row for part in split.values() for row in part]
    if fold == "catalog":
        held = {row["tree"] for row in split["valid"] + split["test"]}
    else:
        people = sorted({r["tree"] for r in rows if not r["tree"].startswith("Execute ")})
        held = set(people[int(fold) :: 6])
    for row in rows:
        row["template"] = gear1.canonicalize_label(row["target_label"], row["context_text"])
    train = [row for row in rows if row["tree"] not in held]
    test = [row for row in rows if row["tree"] in held]
    heads = {h: gear1.MultiClassHead([r[key] for r in train]) for h, key in HEADS.items()}
    examples = [(gear1.extract_features(row), row) for row in train]
    rng = random.Random(42)
    for epoch in range(EPOCHS):
        rate = 0.18 * (0.15 + 0.425 * (1 + math.cos(math.pi * epoch / (EPOCHS - 1))))
        rng.shuffle(examples)
        for features, row in examples:
            for head, key in HEADS.items():
                l2 = 5e-5 if head == "target_label" else 1e-4
                heads[head].step(features, row[key], lr=rate, l2=l2)
    scores = {}
    for head, key in HEADS.items():
        common = [c for c, _ in collections.Counter(r[key] for r in train).most_common(3)]
        score = [0, 0, 0, 0]
        for row in test:
            top = [c for c, _ in heads[head].predict_top_k(gear1.extract_features(row), 3)]
            hits = (top[0] == row[key], row[key] in top, common[0] == row[key], row[key] in common)
            score = [total + hit for total, hit in zip(score, hits)]
        scores[head] = score
    return fold, len(test), len(held), scores


def show(name: str, rows: int, trees: int, scores: dict) -> None:
    print(f"{name}: {rows} rows of {trees} trees")
    for head, (first, three, guess, guess3) in scores.items():
        print(
            f"  {head:<20} first {first:>3} ({first / rows:.1%}), in top 3 {three:>3} ({three / rows:.1%}); "
            f"guess {guess:>3} ({guess / rows:.1%}), {guess3:>3} ({guess3 / rows:.1%})"
        )


def main() -> None:
    data = Path(sys.argv[1] if len(sys.argv) > 1 else "tools/aegis-ai/data")
    folds = ["catalog", *"012345"]
    with ProcessPoolExecutor(len(folds)) as pool:
        done = {r[0]: r[1:] for r in pool.map(run, [(data, fold) for fold in folds])}
    print(json.dumps(done))
    show("catalog trees", *done.pop("catalog"))
    total = {h: [sum(d[2][h][i] for d in done.values()) for i in range(4)] for h in HEADS}
    rows, trees = (sum(d[i] for d in done.values()) for i in (0, 1))
    show("trees written by people", rows, trees, total)


if __name__ == "__main__":
    main()
