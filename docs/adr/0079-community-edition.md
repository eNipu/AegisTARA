# ADR 0079: Community edition

- Status: accepted
- Date: 2026-12-23
- Crates: `aegis-client` (`license_file.rs`, `report/`), `aegis-workbench`
  (`src/app/start.rs`)
- Builds on: `0076-repository-license.md` (PolyForm Noncommercial 1.0.0),
  `0050-standalone-mode.md` (the app without a server)

## Context

ADR 0076 lets anyone use AegisTARA for a noncommercial purpose, but the app
refused to open a project folder without a signed license file, and no build
has a vendor key that could sign one. So nobody but the author could use what
the license allows: a student, a researcher or a consultant who wants to try
the tool on a real project could only look at the samples. A product that
cannot be tried is hard to find and harder to buy.

## Decision

### No license file means the Community edition

An empty license field on the start screen opens or creates a project folder
with everything the standalone app does, without an end date. Nothing is
switched off and nothing is sent anywhere. A file that is chosen but does not
pass the check is still refused: a typo must not turn a paid copy into a
Community copy without a word.

### Every report says so

Reports are the deliverable of a TARA, so that is where the difference shows.
HTML, PDF and DOCX carry "Made with AegisTARA Community, for noncommercial use
only." in the watermark of every page, in the language of the report; the
workbook has it on its Overview sheet and the CSV register in its first line.
With a license file the line is gone. The demo and the sample are Community
work too, and are marked the same way.

### The server still needs a license

`aegis-server` starts only with a valid license file, as before. A team server
is commercial use in almost every case, and it is what the paid editions sell.

## Options considered

- **A trial with an end date.** It needs a clock the user cannot turn back or
  a server of ours, which the product promises not to have (D21), and it takes
  a finished analysis away from someone who may use it for free.
- **Fewer features without a license.** Every switched-off feature is one the
  reader of a review cannot judge, and each one is a branch to test.
- **Trust alone, no mark.** Then a company has no moment at which it learns
  that commercial work needs a license.

## Consequences

- The mark is a reminder, not a lock: the source is public and a determined
  user can build a copy without it. The license, not the code, forbids
  commercial use.
- One field, `ReportContext::community`, decides the mark. A new kind of export
  must write it; `start_local.rs` and `report_language.rs` test the ones there
  are. The SVG of a single attack tree has no place for text and is not marked.
- Commercial license files are signed with the vendor key whose public half is in
  `vendor.keys` (since 2026-12-26). Keeping the private half is the owner's step.
