# ADR 0080: Security test findings as evidence

- Status: accepted
- Date: 2026-12-23
- Crates: `aegis-client` (`findings/`), `aegis-workbench`
  (`src/app/findings_tab.rs`), `aegis-model` (`element.rs`, `lint.rs`)
- Builds on: `0068-generic-element-store.md` (verification records), D6 (provenance)

## Context

A TARA says what an attacker could do. A penetration test says what one did.
Today the two meet in a meeting or in a spreadsheet: the tester's report is a
PDF or a table, and somebody types the parts that matter into the analysis, or
does not. An assessor then asks which threat was tested, with what result, and
whether the fix was tested again.

ISO/SAE 21434 asks for exactly that link: weaknesses found in verification and
validation go back into the analysis. The EU Cyber Resilience Act asks for
regular tests and for a documented assessment that takes them into account.

We looked at ARTEX (github.com/baarai/artex), an agent that runs penetration
tests by itself, as a way to get such results. Its idea of a finding is good: a
claim counts only with evidence that has a fingerprint, and a retest updates
the claim. The software itself does not belong in this product:

- It is under AGPL-3.0, which our license rules do not admit (D5).
- It attacks systems. A tool that holds a customer's list of weaknesses must
  not also be able to attack, by mistake or by a trick.
- An advisory (GHSA-9fqx-7xv3-gj58) shows text of a tested system reaching the
  agent as an instruction and running commands on the tester's machine.

## Decision

### Read the tester's file, whoever made it

**File > Import test findings** reads SARIF 2.1.0 (what scanners write), a JSON
list, CSV, or an Excel workbook (what testing firms write), with English or
Japanese column names. The format is told from the content. There is no
connection to a tool and no tool is preferred; the output of ARTEX can be read
like any other list.

### One finding is one verification record

The record carries the title, the tester's words, the result (`failed`: still
there, `open`: cannot confirm, `passed`: fixed) and links to the threat
scenarios, controls and requirements it is about. IDs of the project in the
file (`T02`, `SC08`) become links; the user can change them before importing.
Verification records could only be linked to requirements before; now also to
threats and controls. The import has the source "import" (D6) and is one step
to undo.

### A retest finds the same records

The tester's own identifier is kept as an external reference (`finding`). A
later file with the same identifier updates the record and adds a line to its
history: date, status, file name and SHA-256 of the file. A finding the file
does not name keeps its result. Two testers can both have a "finding 1", so
the screen says when the record has another title.

### Doubt counts against us

A status we do not know reads as "still there", never as "fixed". False
positives and duplicates are left out and counted on the screen. A record with
the result `failed` is a warning in the problems list until it is fixed, at the
threat it is about. The risk is not changed by the import: a person rates it.

### Text from outside stays text

Titles and descriptions are shown and printed as plain text, with lengths and
counts capped (16 MiB, 1000 findings). Nothing in the file is run, fetched or
handed to an assistant as an instruction.

## Options considered

- **Build ARTEX or a scanner in.** See the reasons above.
- **A finding as its own kind of object.** Verification records already have a
  method, a result and links, are in the reports and count for coverage. A
  second kind would split the evidence into two places.
- **Lower the feasibility rating by itself when a test got through.** A test
  proves one path on one sample. What that means for the rating is a judgement
  the assessor will ask a person about.

## Consequences

- `ENGINE_SEMANTICS_VERSION` is 3: an older app would not know links from a
  verification record to a threat or a control.
- The evidence file itself is not stored; its fingerprint is. The user keeps
  the file with the project's documents.
- A pack that declares its own results keeps its labels; the three keys above
  are used when a finding is imported.
