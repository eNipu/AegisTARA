#!/usr/bin/env python3
"""teacher.py <out dir> <url> [how many]: a larger open model writes practice analyses.

It invents a product of each kind in products.json and works through it in four
steps: product, damage, threats, ways to attack. Then it reviews its own items
as an auditor, and what it does not call good is dropped. No kind is close to an
analysis of the test (the examples of the app and the museum showcase): those
are for measuring only. A run that stopped goes on where it was."""

import json
import re
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import kit
from kit import TEXT, obj

PRODUCTS = json.loads((Path(__file__).parent / "products.json").read_text())
PROPERTIES = ["confidentiality", "integrity", "availability", "authenticity", "authorization", "non-repudiation"]
SYSTEM = (
    "You are a senior product security engineer who writes threat analyses (TARA) that customers and auditors praise for being concrete. "
    "Write plain, short, specific sentences. Name real kinds of attackers (thief, ex-employee, competitor, prankster, organised crime, careless technician) and real ways in. "
    "Never write generic filler such as 'an attacker exploits a vulnerability'. Do not cite standards, catalog IDs or CVEs. Answer with the JSON object only."
)
PRODUCT = """Invent one concrete product of this kind: {product}. Describe it for a threat analysis.
"item": three to five sentences: what it is, who uses it, how the parts talk to each other. "scope": what is in and out.
"components": 5 to 8 parts. "interfaces": 5 to 9 ways in (ports, radios, web interfaces, screens, people's access), each on one component. \
"flows": 4 to 7 data flows, "from" one component "to" another, by their exact names. \
"assets": 5 to 7 things worth protecting (data, commands, functions, keys, records), each with the one or two security properties that matter most. \
"assumptions": 2 statements about the surroundings."""
DAMAGE = """Write 8 damage scenarios for this product, all different, the most serious first: who is harmed and how. \
Think of users, bystanders, the operator, the maker and the law, and of harms people often forget. \
"asset" is the asset whose loss leads to it. "name" is a short title that names the harm to people or business, not the attack. \
"impacts" rates every kind of impact honestly; most damage is not severe in every kind. "why": one or two sentences on who is harmed, how, and why the rating fits."""
THREAT = """Write 12 threat scenarios for this product, all different attack ideas, the most important first, and spread over all assets. \
Include some that analysts often miss: insiders, suppliers, resale and disposal, maintenance, misuse of normal functions, tricking people.
The category must fit what the asset must keep:
{allowed}
"damage" is the damage scenario it leads to. "name": a short title. "story": one or two sentences, who does what through which way in. \
"why": one sentence, why this is a real threat for this product and not a theoretical one."""
WAYS = """Write "root", a short imperative that names the attacker's goal in this threat, and 5 different ways to reach it: \
technical, physical, through people, through suppliers or maintenance. Each way really differs from the others. "goal": short title of the way. \
"steps": the attacker's steps in order, one to four, "do" a short imperative, "via" the place in the product it goes through. \
"why": one sentence, why this way is realistic for this product."""
REVIEW = """Review these {what} as a strict lead auditor. For each number give "verdict": \
"good" (concrete, technically possible for this product, reason convincing), "weak" (generic, far-fetched or the reason does not explain it) or \
"wrong" (impossible here, contradicts the product, or wrong category), or "double" (same idea as an earlier number)."""


def several(item, least, most):
    return {"type": "array", "items": item, "minItems": least, "maxItems": most}


def named(items, title="name"):
    """The items without a repeated or empty title."""
    seen, out = set(), []
    for item in items:
        key = re.sub(r"[\W_]+", "", item[title].lower())
        if key and key not in seen:
            seen.add(key)
            out.append(item)
    return out


def listed(title, lines):
    return title + ":\n" + ("\n".join(f"- {line}" for line in lines) or "- none")


def described(item):
    return f": {item['about']}" if item.get("about") else ""


def context(d, extra=""):
    """What the teacher reads about its own analysis so far."""
    parts = [
        "Product: " + d["item"],
        "Scope: " + d["scope"],
        listed("Components", [c["name"] + described(c) for c in d["components"]]),
        listed("Interfaces", [f"{i['name']} (on {i['component']}){described(i)}" for i in d["interfaces"]]),
        listed("Data flows", [f"{f['name']} ({f['from']} to {f['to']})" for f in d["flows"]]),
        listed("Assets", [f"{a['name']} (must keep: {', '.join(a['properties'])}){described(a)}" for a in d["assets"]]),
        listed("Assumptions", [a["name"] for a in d["assumptions"]]),
        listed("Damage scenarios so far", [x["name"] for x in d["damages"]]),
        listed("Threat scenarios so far", [f"{t['name']} [{t['asset']}, {t['category']}]" for t in d["threats"]]),
    ]
    return "<data>\n" + "\n\n".join(parts) + extra + "\n</data>\n"


def write(url, methodology, lang, product):
    """One whole practice analysis."""
    m = kit.pack(methodology)
    language = "\nWrite every text in " + {"ja": "Japanese.", "en": "English."}[lang]

    def call(user, schema, temperature=0.7):
        try:
            return kit.ask(url, SYSTEM, user + language, schema, temperature, 6000)
        except ValueError:  # cut off in the middle of the JSON
            return kit.ask(url, SYSTEM, user + language, schema, temperature, 6000)

    def good(what, items, lines, extra=""):
        numbered = "\n".join(f"{n}. {line}" for n, line in enumerate(lines, 1))
        schema = obj({str(n): {"enum": ["good", "weak", "wrong", "double"]} for n in range(1, len(lines) + 1)})
        verdicts = call(context(d | {"threats": []}, extra) + REVIEW.format(what=what) + "\n" + numbered, schema, 0)
        return [item for n, item in enumerate(items, 1) if verdicts[str(n)] == "good"]

    part = obj({"name": TEXT, "about": TEXT})
    base = call(PRODUCT.format(product=product), obj({
        "item": TEXT, "scope": TEXT, "components": several(part, 5, 8),
        "interfaces": several(obj({"name": TEXT, "component": TEXT, "about": TEXT}), 5, 9),
        "flows": several(obj({"name": TEXT, "from": TEXT, "to": TEXT}), 4, 7),
        "assets": several(obj({"name": TEXT, "about": TEXT, "properties": several({"enum": PROPERTIES}, 1, 2)}), 5, 7),
        "assumptions": several(TEXT, 2, 2)}))
    components = named(base["components"])
    names = [c["name"] for c in components]
    d = base | {
        "lang": lang, "methodology": methodology, "components": components,
        "interfaces": [i | {"component": i["component"] if i["component"] in names else names[0]} for i in named(base["interfaces"]) if i["name"] not in names],
        "flows": [f for f in base["flows"] if f["from"] in names and f["to"] in names and f["from"] != f["to"]],
        "assets": [a | {"properties": sorted(set(a["properties"]))} for a in named(base["assets"])],
        "assumptions": [{"name": text} for text in base["assumptions"]], "damages": [], "threats": []}
    asset = {"enum": [a["name"] for a in d["assets"]]}

    levels = {c["key"]: {"enum": [level["key"] for level in c["levels"]]} for c in m["impact_categories"]}
    damages = named(call(context(d) + DAMAGE, obj({"damages": several(obj({"asset": asset, "name": TEXT, "impacts": obj(levels), "why": TEXT}), 8, 8)}))["damages"])

    d["damages"] = damages
    breaks = {c["key"]: set(c["violates"]) for c in m["threat_categories"]}
    keeps = {a["name"]: set(a["properties"]) for a in d["assets"]}
    allowed = "\n".join(f"- {name}: " + ", ".join(c for c in breaks if breaks[c] & keep) for name, keep in keeps.items())
    threat = obj({"asset": asset, "category": {"enum": list(breaks)}, "damage": {"enum": [x["name"] for x in damages]}, "name": TEXT, "story": TEXT, "why": TEXT})
    threats = named(call(context(d) + THREAT.format(allowed=allowed), obj({"threats": several(threat, 12, 12)}))["threats"])
    threats = [t for t in threats if breaks[t["category"]] & keeps[t["asset"]]]

    kept = good("damage scenarios", damages, [f"{x['name']} {json.dumps(x['impacts'])} {x['why']}" for x in damages])
    threats = good("threat scenarios", threats, [f"[{t['asset']}, {t['category']}] {t['name']}: {t['story']} Why: {t['why']}" for t in threats])
    left = {x["name"] for x in kept}
    d["damages"], d["threats"] = kept, [t | {"damages": [t["damage"]] if t["damage"] in left else []} for t in threats]

    place = {"enum": names + [i["name"] for i in d["interfaces"]]}
    way = obj({"goal": TEXT, "steps": several(obj({"do": TEXT, "via": place}), 1, 4), "why": TEXT})
    for t in d["threats"][:6]:
        extra = f"\n\nThreat: {t['name']} [{t['asset']}, {t['category']}]\n{t['story']}"
        try:
            reply = call(context(d, extra) + WAYS, obj({"root": TEXT, "paths": several(way, 5, 5)}))
            ways = named(reply["paths"], "goal")
            lines = [f"{w['goal']}: " + "; then ".join(f"{s['do']} (via {s['via']})" for s in w["steps"]) + f" Why: {w['why']}" for w in ways]
            t["root"], t["paths"] = reply["root"], good("ways to carry out the threat", ways, lines, extra)
        except (OSError, ValueError) as error:
            print(f"  no ways for {t['name']}: {error}", flush=True)
    return d


def main(out, url, count):
    out.mkdir(parents=True, exist_ok=True)

    def one(n):
        file, start = out / f"{n:02}.json", time.time()
        if file.exists():
            return
        try:
            d = write(url, *PRODUCTS[n])
        except (OSError, ValueError, KeyError) as error:
            print(n, "failed:", error, flush=True)
            return
        file.write_text(json.dumps(d, ensure_ascii=False, indent=1))
        print(n, PRODUCTS[n][2], f"{len(d['damages'])} damages, {len(d['threats'])} threats, {time.time() - start:.0f} s", flush=True)

    # Mixed, so that a run cut short still covers every methodology and language.
    order = sorted(range(len(PRODUCTS)), key=lambda n: n * 37 % len(PRODUCTS))[:count]
    with ThreadPoolExecutor(4) as pool:
        list(pool.map(one, order))


if __name__ == "__main__":
    main(Path(sys.argv[1]), sys.argv[2], int(sys.argv[3]) if len(sys.argv) > 3 else len(PRODUCTS))
