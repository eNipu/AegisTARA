#!/usr/bin/env python3
"""Checks of this kit. They need the golden tool: cargo build -p aegis-server --bin aegis-golden"""

import json
import tempfile
import unittest
from pathlib import Path

import kit
import rows

HERE = Path(__file__).parent


class Rows(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.folder = tempfile.TemporaryDirectory()
        cls.addClassCleanup(cls.folder.cleanup)
        cls.out = Path(cls.folder.name)
        practice = json.loads((HERE / "example.json").read_text())
        threats = {t["name"]: t for t in practice["threats"]}
        cls.refused, cls.poor = (t["name"] for t in practice["threats"][:2])
        threats[cls.refused]["why"] += " It costs 8317 euros."  # not a number of this product

        def answer(case, _):  # a teacher that gives back what was hidden
            if case["feature"] == "missed_threats":
                gone = [threats[n] for n in case["hide"] if n in threats]
                return {"threats": [{"damage": "new", "key": f"{t['asset']} / {t['category']}", **{k: t[k] for k in ("name", "story", "why")}} for t in gone]}
            if case["feature"] == "missed_damages":
                return {"damages": [{k: x[k] for k in ("asset", "name", "why")} for x in practice["damages"] if x["name"] in case["hide"]]}
            if case["feature"] == "missed_reasons":
                entries = practice["threats" if "threat" in case["ask"] else "damages"][:8]
                return {"reasons": [{"key": x["name"], "why": x["why"]} for x in entries]}
            ways = threats[case["ask"]["missed_paths"]["threat"]]["paths"]
            return {"paths": [w for w in ways if w["goal"] in case["hide"]]}

        def rate(_, ideas):
            return [{"idea": "weak" if cls.poor in i else "good", "reason": "specific"} for i in ideas]

        cls.suite = rows.suite_of({"p00": practice})
        cls.count = rows.build(cls.suite, cls.out, answer, rate)
        cls.rows = [json.loads(line) for line in (cls.out / "train.jsonl").read_text().splitlines()]

    def test_prompts_are_the_gateways_own(self):
        sent = [m for m in kit.prompts(self.out / "suite.json").values()]
        self.assertTrue(self.rows)
        for row in self.rows:
            self.assertIn(row["messages"][:2], sent)

    def test_the_answer_is_not_in_the_question(self):
        for row in self.rows:
            _, question, answer = (m["content"] for m in row["messages"])
            for kind, ideas in json.loads(answer).items():
                if kind == "reasons":
                    continue  # there the title is the question
                for idea in ideas:
                    self.assertNotIn(f"- {idea[kit.KINDS[kind]]}", question)

    def test_a_refused_or_poor_idea_is_not_taught(self):
        self.assertGreater(self.count["refused by the gateway"], 0)
        self.assertGreater(self.count["not good enough"], 0)
        answers = [json.loads(r["messages"][2]["content"]) for r in self.rows]
        taught = {t["name"] for a in answers for t in a.get("threats", [])}
        self.assertTrue(taught)
        self.assertFalse(taught & {self.refused, self.poor})

    def test_a_judge_sees_what_was_hidden(self):
        for case in self.suite["cases"]:
            if case["feature"] == "missed_reasons":
                continue  # nothing to find again
            self.assertTrue(kit.hidden(self.suite, case), case["id"])


class Words(unittest.TestCase):
    def test_a_japanese_idea_has_no_stray_words(self):
        self.assertTrue(rows.clean({"why": "点検用のnfcタグを使う。"}, "nfcタグ"))
        self.assertFalse(rows.clean({"why": "その案件は二度とwonできない。"}, "案件"))
        self.assertFalse(rows.clean({"why": "这个锁を開ける。"}, "錠"))


if __name__ == "__main__":
    unittest.main()
