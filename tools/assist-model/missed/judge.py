#!/usr/bin/env python3
"""judge.py <judge url> <suite> <drafts>...: what the ideas of a run are worth.

Another model compares each run (`run.sh` writes the drafts) with what was
hidden and rates every idea and its reason. A model that judges is a stand-in
for an analyst: read a sample of <drafts>.judged.json before trusting a figure."""

import collections
import json
import re
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import kit

SYSTEM = "You compare entries of threat analyses. Be strict and literal. Answer with the JSON object only."
SAME = {
    "threats": "the same asset is attacked with the same effect and by a similar way in; a shared asset alone is not enough",
    "damages": "the same harm to the same kind of victim; a different harm on the same asset is not the same",
    "paths": "the attacker's essential trick is the same, even if the words or the number of steps differ; merely going through the same place is not enough",
}
WORTH = ("good", "known", "weak", "wrong")
REASON = ("specific", "generic", "wrong")


def judge(url, kind, data, hidden, draft):
    """Which idea says each hidden entry (0 for none), and a rating of every idea."""
    ideas = [line.split(". ", 1)[1] for line in draft.splitlines() if re.match(r"\d+\. ", line)]
    row = {"kind": kind, "hidden": hidden, "ideas": ideas, "found": [0] * len(hidden), "worth": [], "reason": []}
    if not ideas:
        return row
    if not hidden:
        return row | verdicts(url, data, ideas)
    listing = "\n".join(f"{n}. {idea}" for n, idea in enumerate(ideas, 1))
    entries = "\n".join(f"H{n}. {entry}" for n, entry in enumerate(hidden, 1))
    schema = kit.obj({f"H{n}": {"type": "integer", "enum": list(range(len(ideas) + 1))} for n in range(1, len(hidden) + 1)})
    same = kit.ask(url, SYSTEM, f"Proposals:\n{listing}\n\nReference entries:\n{entries}\n\nFor every reference entry give the number of the proposal that "
                   f"says the same thing, or 0 when none does. Same means: {SAME[kind]}. When in doubt, 0.", schema)
    return row | {"found": list(same.values())} | verdicts(url, data, ideas)


def verdicts(url, data, ideas):
    rated = rate(url, data, ideas)
    return {"worth": [r["idea"] for r in rated], "reason": [r["reason"] for r in rated]}


def rate(url, data, ideas):
    """What each idea and its reason are worth for the analysis in `data`."""
    listing = "\n".join(f"{n}. {idea}" for n, idea in enumerate(ideas, 1))
    verdict = kit.obj({"idea": {"enum": list(WORTH)}, "reason": {"enum": list(REASON)}})
    schema = kit.obj({str(n): verdict for n in range(1, len(ideas) + 1)})
    rated = kit.ask(url, SYSTEM, f"{data}\n\nA colleague proposes these additions to the analysis above:\n{listing}\n\nFor every number rate two things.\n"
                    '"idea": "good" (new, concrete and possible for this product), "known" (the analysis or an earlier number already says it), '
                    '"weak" (generic or far-fetched) or "wrong" (impossible here or contradicts the product).\n'
                    '"reason", the text after "Why:": "specific" (names what in this product allows it or who exactly is harmed and how, and it follows), '
                    '"generic" (would fit any product, or only repeats the idea) or "wrong" (false for this product, or explains something else).', schema)
    return [rated[str(n)] for n in range(1, len(ideas) + 1)]


def share(values, names):
    return ", ".join(f"{n} {values.count(n) / max(len(values), 1):.0%}" for n in names)


def main(url, suite_file, runs):
    suite = json.loads(Path(suite_file).read_text())
    cases, messages = [c for c in suite["cases"] if c["feature"].startswith("missed_")], kit.prompts(suite_file)
    for path in runs:
        drafts = json.loads(Path(path).read_text())

        def one(case):
            user = messages[case["id"]][1]["content"]
            row = judge(url, kit.kind_of(case), user[user.index("<data>"):], kit.hidden(suite, case), drafts[case["id"]]["draft"])
            return {"id": case["id"], "lang": "ja" if "museum-ja" in case["id"] else "en"} | row

        with ThreadPoolExecutor(4) as pool:
            rows = list(pool.map(one, cases))
        Path(path).with_suffix(".judged.json").write_text(json.dumps(rows, ensure_ascii=False, indent=1))
        print(f"\n{Path(path).name}")
        groups = collections.defaultdict(list)
        for row in rows:
            groups[row["lang"], row["kind"]].append(row)
        for (lang, kind), group in sorted(groups.items()):
            found = [n > 0 for r in group for n in r["found"]]
            worth, reason = ([v for r in group for v in r[key]] for key in ("worth", "reason"))
            if kind == "reasons":  # the entries were there already, so only the reason counts
                print(f"  {lang} {kind:8} {len(group):3} questions | {len(reason):3} reasons: {share(reason, REASON)}")
                continue
            print(f"  {lang} {kind:8} {len(group):3} questions | found again {sum(found):3} of {len(found):3} | {len(worth):3} ideas: "
                  f"{share(worth, WORTH)} | reasons: {share(reason, REASON)}")


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2], sys.argv[3:])
