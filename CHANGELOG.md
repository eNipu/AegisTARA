# Changelog

What changed for the people who use AegisTARA, newest first. Decisions behind the
changes are in [docs/adr](docs/adr).

## Unreleased: the first release, 1.0

### The analysis

- Methodology packs for ISO/SAE 21434 with UN R155, the EU Cyber Resilience Act
  (Annex I) and STRIDE for cloud services. A project keeps the version of the pack
  it was made with.
- Item definition with text, architecture diagram and sketches; assets, damage
  scenarios, threat scenarios, attack trees, controls, requirements, goals and
  claims, misuse cases, conditions and assumptions.
- An explanation for every risk: the deciding step, the control that holds it
  down, and the way to the cause.
- What-if: switch assumptions, options and controls and see the risks that change,
  before anything is saved.
- Seven complete example projects from different industries, in English and
  Japanese.
- The whole window in English or Japanese, with its error messages and the names
  of undo steps.

### Evidence and exchange

- **Security test findings:** import a penetration test as CSV, Excel, SARIF or
  JSON. Findings are linked to threats, controls and requirements, stay a warning
  until they are fixed, and are updated by the retest.
- Import of Excel workbooks and of Word, PDF and Markdown documents; exchange of
  requirements as ReqIF.
- Reports as PDF, Word, Excel and HTML in English, Japanese or both; the risk
  register as CSV; attack trees as SVG.

### AI suggestions

- On a server project, a language model on your own hardware proposes threats,
  damage scenarios and attack paths the analysis does not have yet, each with its
  reason, and writes reasons for the entries that are there. People accept or
  reject every proposal; the model rates nothing.
- Off until an administrator switches it on in App settings, Administration, and
  only after the model has passed its check on that server. No project data leaves
  the server.

### Working together

- A server on your own machines with password or company sign-in, roles for people
  and groups, one editor at a time, reviews, baselines and an audit trail.
- Air-gapped installation from an offline bundle.

### Free use

- **Community edition:** every feature of the desktop app without a license file,
  for noncommercial use. Reports say that they were made with it.
