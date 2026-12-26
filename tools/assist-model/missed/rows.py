#!/usr/bin/env python3
"""rows.py <practice dir> <out dir> <teacher url>: training rows from practice analyses.

Parts of each analysis are hidden, as in the test, and the teacher answers the
gateway's own request about it. An idea is left out of its row when the gateway
would refuse it (a stand-in server plays the answers to a live run), when it
mixes languages, or when the teacher, asked as a judge, does not call the idea
good and its reason specific."""

import collections
import json
import random
import re
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import judge
import kit

def clean(idea, question):
    """Whether the texts of an idea stay in one language. The teacher sometimes
    drops an English or Chinese word into a Japanese sentence."""
    text = " ".join(v for v in idea.values() if isinstance(v, str)) + " ".join(s["do"] for s in idea.get("steps", []))
    if not re.search(r"[ぁ-んァ-ン]", text):
        return True
    try:
        text.encode("cp932")  # has no characters that only Chinese uses
    except UnicodeEncodeError:
        return False
    return all(word in question for word in re.findall(r"[a-z]{3,}", text))


def tree(threat):
    """The attack tree of a threat, one branch per way."""
    ways = []
    for way in threat["paths"]:
        steps = [{"label": s["do"], "via": s["via"]} for s in way["steps"]]
        ways.append({"label": way["goal"], "gate": "SEQ", "children": steps})
    return {"label": threat["root"][:250], "gate": "OR", "children": ways}


def project(d):
    """A practice analysis in the form of the golden suite."""
    parts = [x for kind in ("components", "interfaces", "assets") for x in d[kind]]
    return {
        "methodology": d["methodology"],
        "item": d["item"],
        "scope": d["scope"],
        "components": [c["name"] for c in d["components"]],
        "interfaces": [{"name": i["name"], "component": i["component"]} for i in d["interfaces"]],
        "flows": d["flows"],
        "assumptions": [a["name"] for a in d["assumptions"]],
        "assets": [{"name": a["name"], "properties": a["properties"]} for a in d["assets"]],
        "damages": [x["name"] for x in d["damages"]],
        "impacts": {x["name"]: dict(x["impacts"]) for x in d["damages"]},
        "threats": [{k: t[k] for k in ("name", "asset", "category")} for t in d["threats"]],
        "about": {x["name"]: x["about"] for x in parts if x.get("about")},
        "trees": {t["name"]: tree(t) for t in d["threats"] if len(t.get("paths", [])) > 1},
    }


def questions(d, rng):
    """(kind, what to hide, threat) for the questions about one analysis."""
    threats, damages = d["threats"], d["damages"]
    names = [x["name"] for x in damages]
    for turn in range(3 if len(threats) > 5 else 0):
        gone = rng.sample(threats, rng.randint(4, min(8, len(threats) - 1)))
        # In the last turn some damage is missing too, so that "new" is an answer.
        unknown = [n for n in names if turn == 2 and rng.random() < 0.3]
        yield "threats", [t["name"] for t in gone] + unknown, None
    for _ in range(2 if len(damages) > 4 else 0):
        lost = set(rng.sample(names, rng.randint(3, min(5, len(damages) - 1))))
        told = [t["name"] for t in threats if lost & set(t["damages"])]
        yield "damages", [*lost, *told], None
    taken = {x["name"] for x in threats + damages}  # hiding goes by name
    for t in threats:
        ways = [w["goal"] for w in t.get("paths", []) if w["goal"] not in taken]
        if len(ways) > 1:
            most = len(ways) if rng.random() < 0.2 else len(ways) - 1
            yield "paths", rng.sample(ways, min(3, most)), t["name"]
    # Why the entries of the analysis are there; nothing is hidden but their texts.
    yield "threat_reasons", [], None
    yield "damage_reasons", [], None


def play(answers, suite, *more):
    """A live run in which the model's answer to each user message is `answers[message]`."""

    class Model(BaseHTTPRequestHandler):
        def do_POST(self):
            body = json.loads(self.rfile.read(int(self.headers["content-length"])))
            text = answers[body["messages"][1]["content"]]
            reply = json.dumps({"choices": [{"message": {"content": text}, "finish_reason": "stop"}]}).encode()
            self.send_response(200)
            self.send_header("content-length", str(len(reply)))
            self.end_headers()
            self.wfile.write(reply)

        def log_message(self, *_):
            pass

    server = ThreadingHTTPServer(("127.0.0.1", 0), Model)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        return kit.golden(suite, "live", f"http://127.0.0.1:{server.server_port}", *more)
    finally:
        server.shutdown()
        server.server_close()


def suite_of(analyses, seed=7):
    """The questions about all analyses, in the form of the golden suite."""
    rng, cases = random.Random(seed), []
    for key, d in analyses.items():
        for n, (kind, hide, threat) in enumerate(questions(d, rng)):
            cases.append({
                "id": f"{key}-{kind}-{n}", "domain": d["methodology"], "feature": f"missed_{kind.split('_')[-1]}", "prompt_context": "practice", "project": key, "hide": hide,
                "ask": {"missed_paths": {"threat": threat}} if threat else f"missed_{kind}",
                "case": {"expected": [{"key": "practice", "rating": None}], "citable": []},
                "thresholds": {"recall": 0, "precision": 0, "rating_agreement": 0},
            })
    return {"suite_version": "practice", "description": "Practice.", "projects": {k: project(d) for k, d in analyses.items()}, "cases": cases}


def build(suite, out, answer, rate):
    """Writes train.jsonl and valid.jsonl; returns the counts.

    `answer(case, request)` is what the teacher answers to the gateway's request,
    `rate(data, ideas)` what it says each idea is worth."""
    path, asked = out / "suite.json", out / "answers.json"
    path.write_text(json.dumps(suite, ensure_ascii=False))
    requests = kit.requests(path)
    answers = json.loads(asked.read_text()) if asked.exists() else {}  # a run that stopped goes on

    def one(case):
        if case["id"] not in answers:
            answers[case["id"]] = answer(case, requests[case["id"]])

    with ThreadPoolExecutor(4) as pool:
        for n, _ in enumerate(pool.map(one, suite["cases"]), 1):
            if n % 50 == 0:
                asked.write_text(json.dumps(dict(answers), ensure_ascii=False))
                print(n, "of", len(suite["cases"]), "answered", flush=True)
    asked.write_text(json.dumps(answers, ensure_ascii=False))

    user = {c: r["messages"][1]["content"] for c, r in requests.items()}
    text = lambda x: json.dumps(x, ensure_ascii=False)
    play({user[c]: text(a) for c, a in answers.items()}, path, "--drafts", str(out / "checked.json"))
    checked, count = json.loads((out / "checked.json").read_text()), collections.Counter()

    def good(case):
        (kind, ideas), = answers[case["id"]].items()
        lines = [line.split(". ", 1)[1] for line in checked[case["id"]]["draft"].splitlines() if re.match(r"\d+\. ", line)]
        found = [(i, next((line for line in lines if i[kit.KINDS[kind]].strip() in line), None)) for i in ideas]
        passed = [(i, line) for i, line in found if line]
        whole = [(i, line) for i, line in passed if clean(i, user[case["id"]])]
        verdicts = rate(user[case["id"]], [line for _, line in whole]) if whole else []
        # The entry a reason is for is in the analysis, so nobody can call it a new idea.
        kept = [i for (i, _), v in zip(whole, verdicts) if v["reason"] == "specific" and (kind == "reasons" or v["idea"] == "good")]
        count.update({"ideas": len(ideas), "refused by the gateway": len(ideas) - len(passed),
                      "in mixed language": len(passed) - len(whole), "not good enough": len(whole) - len(kept), "kept": len(kept)})
        return kind, kept

    rows = {"train": [], "valid": []}
    with ThreadPoolExecutor(4) as pool:
        for case, (kind, kept) in zip(suite["cases"], pool.map(good, suite["cases"])):
            if kept:
                # Whole products are held back, never single rows of one.
                split = "valid" if int(case["project"][1:]) % 10 == 3 else "train"
                rows[split].append({"messages": [*requests[case["id"]]["messages"], {"role": "assistant", "content": text({kind: kept})}]})
                count[f"{split} {kind}"] += 1
    for split, lines in rows.items():
        random.Random(7).shuffle(lines)
        (out / f"{split}.jsonl").write_text("".join(text(x) + "\n" for x in lines))
    return dict(count)


if __name__ == "__main__":
    source, target, url = Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3]
    target.mkdir(parents=True, exist_ok=True)
    analyses = {f"p{f.stem}": json.loads(f.read_text()) for f in sorted(source.glob("*.json"))}
    print(build(suite_of(analyses), target, lambda _, request: kit.send(url, request), lambda data, ideas: judge.rate(url, data, ideas)))
