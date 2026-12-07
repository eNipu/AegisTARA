#!/usr/bin/env python3
"""Unit tests for the local small-model kit (`tools/assist-model/`)."""

from __future__ import annotations

import json
import sys
import unittest
from pathlib import Path

KIT_DIR = Path(__file__).resolve().parent
if str(KIT_DIR) not in sys.path:
    sys.path.insert(0, str(KIT_DIR))

import build_dataset  # noqa: E402
import eval_golden_mlx  # noqa: E402


class TestBuildDataset(unittest.TestCase):
    def test_dataset_is_gateway_aligned_and_leak_free(self) -> None:
        examples = build_dataset.build_examples()
        self.assertGreaterEqual(len(examples), 50)

        features_seen: set[str] = set()
        for row in examples:
            msgs = row["messages"]
            self.assertEqual([m["role"] for m in msgs], ["system", "user", "assistant"])
            parsed = json.loads(msgs[2]["content"])
            self.assertIn("items", parsed)
            self.assertIn("citations", parsed)
            self.assertIsInstance(parsed["items"], list)
            self.assertGreater(len(parsed["items"]), 0)
            keys_lower = [item["key"].strip().lower() for item in parsed["items"]]
            self.assertEqual(len(keys_lower), len(set(keys_lower)), f"Duplicate keys in {keys_lower}")
            for item in parsed["items"]:
                self.assertIn(" / ", item["key"])
                self.assertIn("rating", item)
            for feat in ("threat_suggestions", "damage_writer", "rating_rationale"):
                if f"Feature: {feat}" in msgs[1]["content"]:
                    features_seen.add(feat)

        self.assertEqual(
            features_seen,
            {"threat_suggestions", "damage_writer", "rating_rationale"},
        )

    def test_leakage_guard_catches_golden_key(self) -> None:
        leaky = [
            build_dataset.chat_example(
                build_dataset.SYSTEM_PROMPT_GATEWAY_V2,
                "Feature: threat_suggestions\nContext: test",
                json.dumps(
                    {
                        "items": [{"key": "CAN-FD Braking Command / Spoofing", "rating": "high"}],
                        "citations": ["UN-R155-4.3.1"],
                    }
                ),
            )
        ]
        with self.assertRaises(AssertionError):
            build_dataset.verify_no_golden_leakage(leaky)


class TestEvalGoldenMlx(unittest.TestCase):
    def test_v1_and_v2_prompt_builders(self) -> None:
        case = {
            "id": "demo",
            "feature": "threat_suggestions",
            "domain": "ISO/SAE 21434",
            "prompt_context": "Example ECU over CAN.",
            "case": {"citable": ["UN-R155-4.3.1", "CAPEC-94"]},
        }
        m1 = eval_golden_mlx.build_messages(case, prompt_version="v1")
        m2 = eval_golden_mlx.build_messages(case, prompt_version="v2")
        self.assertEqual(len(m1), 2)
        self.assertEqual(len(m2), 2)
        self.assertIn("<Concise Asset or Interface / Threat Category>", m2[1]["content"])
        self.assertIn("CAPEC-94, UN-R155-4.3.1", m2[1]["content"])

    def test_parse_json_response_strips_think_and_fences(self) -> None:
        raw = (
            "<think>reasoning</think>\n```json\n"
            '{"items":[{"key":"Brake Command / Spoofing","rating":"HIGH"}],'
            '"citations":["UN-R155-4.3.1"]}\n```'
        )
        parsed, valid = eval_golden_mlx.parse_json_response(raw)
        self.assertTrue(valid)
        self.assertEqual(
            parsed,
            {
                "items": [{"key": "Brake Command / Spoofing", "rating": "high"}],
                "citations": ["UN-R155-4.3.1"],
            },
        )


if __name__ == "__main__":
    unittest.main()
