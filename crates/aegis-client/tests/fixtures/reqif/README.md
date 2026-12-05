# ReqIF fixtures

These exports from requirements tools are used by `tests/reqif.rs` to
check that a standalone project can exchange requirements with external
systems. They are redistributed unchanged under the Apache License 2.0.

## tool-a.reqif — Siemens Polarion

- Tool: Siemens Polarion, ReqIF Round-trip extension (`SOURCE-TOOL-ID`
  `Polarion`, `REQ-IF-TOOL-ID` `Polarion ReqIF Roundtrip`); the file states
  no product version (`REQ-IF-VERSION` 1.0). Its title is "Test export".
- Source: the ReqIF test corpus of `Tob1as864/ReqIF-Parser-Java`,
  `src/test/resources/corpus/Polarion/02_example/sample.reqif`, which
  copied it unchanged from the test suite of the Python library *reqif*
  (`strictdoc-project/reqif`, commit
  `b36694051d6b0502682bcd8f83567d4e1f387d1b`, folder
  `tests/integration/examples`, file `sample1_polarion.reqif`). The corpus
  README documents each file's exporting tool.
- Redistribution basis: Apache License 2.0 (the corpus ships
  `LICENSE-Apache-2.0.txt`; the upstream project is Apache-2.0).
- Redactions: none made here; the sample was already anonymized upstream
  (a creator address reads `redacted@mail.com`).

## tool-b.reqif — IBM Rational DOORS

- Tool: IBM Rational DOORS (`SOURCE-TOOL-ID`). The file itself was written
  by MagicDraw (`REQ-IF-TOOL-ID` 1.0) when the MBD demonstrator's
  requirements were taken through the GfSE CASCaDE model-based round trip,
  so the exported data is DOORS data carried by a MagicDraw writer.
- Source: `GfSE/CASCaDE-Verification-and-Validation`,
  `MBD-Demonstrator-RM/1_SOURCE/01 - Requirements/MBE_demonstrator_RM_control_v1.reqif`.
- Redistribution basis: Apache License 2.0 (the repository's `LICENSE`).
- Redactions: none.

## Why no IBM DOORS Next file

The slice prefers Polarion and IBM DOORS Next. No genuine DOORS Next export
carrying redistribution permission could be verified: the DOORS Next-labelled
files found in public repositories were hand-authored samples that only
carry the tool id (future-dated `LAST-CHANGE` values, invented identifiers),
so tool-b uses an IBM Rational DOORS export instead.

## strictdoc.reqif — StrictDoc

- Tool: StrictDoc 0.33.0, ReqIF 1.0 export. Both tool IDs in the header
  are `strictdoc`.
- Source: `strictdoc.sdoc` in this directory. It defines a synthetic
  requirement, a goal, and a directed `Refines` relation between them.
  Both files are distributed under this repository's Apache License 2.0.
- To reproduce the structure, run
  `uvx --from strictdoc==0.33.0 strictdoc export --formats=reqif-sdoc --output-dir out strictdoc.sdoc`.
  The exporter generates fresh IDs and timestamps on each run.
