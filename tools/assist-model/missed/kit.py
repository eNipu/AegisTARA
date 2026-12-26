"""What these scripts share: the question suite, the golden tool and one call to a model server.

The gateway in Rust is the only place where prompts and answer checks are written
(crates/aegis-server/src/ai_gateway). Everything here goes through `aegis-golden`."""

import json
import os
import subprocess
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
GOLDEN = os.environ.get("AEGIS_GOLDEN", str(ROOT / "target/debug/aegis-golden"))
KINDS = {"threats": "name", "damages": "name", "paths": "goal", "reasons": "key"}  # and the title of an idea
TEXT = {"type": "string"}


def pack(methodology):
    path = ROOT / f"crates/aegis-model/packs/{methodology}.json"
    return json.loads(path.read_text())["methodology"]


def obj(properties):
    return {"type": "object", "properties": properties, "required": list(properties), "additionalProperties": False}


def golden(suite, mode, url="http://127.0.0.1:1", *more):
    """Runs the project's golden tool; returns (standard output, standard error)."""
    cmd = [GOLDEN, "--suite", str(suite), "--mode", mode, "--url", url, "--model", "local", *more]
    done = subprocess.run(cmd, capture_output=True, text=True)
    if done.returncode > 1:  # 1 is "ran, did not pass"
        raise SystemExit(done.stderr[-2000:])
    return done.stdout, done.stderr


def requests(suite):
    """The exact requests the gateway sends, by case ID."""
    out, _ = golden(suite, "prompts")
    return {row["case"]: row["request"] for row in map(json.loads, out.splitlines())}


def prompts(suite):
    """Only the messages of those requests."""
    return {case: request["messages"] for case, request in requests(suite).items()}


def kind_of(case):
    return case["feature"].removeprefix("missed_")


def hidden(suite, case):
    """The entries a case hides, as the author of the analysis wrote them. A question for
    reasons hides no entry: there is nothing to find again, only reasons to rate."""
    spec, kind, gone = suite["projects"][case["project"]], kind_of(case), set(case.get("hide", []))
    about = spec.get("about", {})
    if kind == "threats":
        return [f"[{t['asset']} / {t['category']}] {t['name']}: {about.get(t['name'], '')}" for t in spec["threats"] if t["name"] in gone]
    if kind == "damages":
        return [f"{name}: {about.get(name, '')}" for name in spec["damages"] if name in gone]
    if kind == "reasons":
        return []
    tree = spec["trees"][case["ask"]["missed_paths"]["threat"]]
    return [f"{b['label']}: " + "; ".join(steps(b)) for b in tree["children"] if b["label"] in gone]


def steps(node):
    if node.get("children"):
        return [line for child in node["children"] for line in steps(child)]
    return [node["label"] + (f" ({node['via']})" if node.get("via") else "")]


def ask(url, system, user, schema, temperature=0.0, max_tokens=3000):
    """One answer of an OpenAI-compatible server, held to `schema`."""
    return send(url, {
        "model": "local",
        "temperature": temperature,
        "max_tokens": max_tokens,
        "messages": [{"role": "system", "content": system}, {"role": "user", "content": user}],
        "response_format": {"type": "json_schema", "json_schema": {"name": "answer", "strict": True, "schema": schema}},
    })


def send(url, body):
    request = urllib.request.Request(f"{url}/v1/chat/completions", json.dumps(body).encode(), {"content-type": "application/json"})
    with urllib.request.urlopen(request, timeout=900) as reply:
        return json.loads(json.load(reply)["choices"][0]["message"]["content"])


if __name__ == "__main__":  # kit.py <all questions> <out>: only the ones about what was missed
    import sys

    everything = json.loads(Path(sys.argv[1]).read_text())
    everything["cases"] = [c for c in everything["cases"] if c["feature"].startswith("missed_")]
    used = {c["project"] for c in everything["cases"]}
    everything["projects"] = {k: v for k, v in everything["projects"].items() if k in used}
    Path(sys.argv[2]).write_text(json.dumps(everything, ensure_ascii=False, indent=1))
    print(len(everything["cases"]), "questions about", len(used), "analyses")
