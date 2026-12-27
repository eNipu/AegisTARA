# Changelog

What changed for the people who use AegisTARA, newest first. Decisions behind the
changes are in [docs/adr](docs/adr).

## 1.0.0 (2026-12-28): the first release

### The analysis

- Methodology packs for ISO/SAE 21434 with UN R155, the EU Cyber Resilience Act
  (Annex I) and STRIDE for cloud services. A project keeps the version of the pack
  it was made with.
- Item definition with text, architecture diagram and sketches; assets, damage
  scenarios, threat scenarios, attack trees, controls, requirements, goals and
  claims, misuse cases, conditions and assumptions.
- **Systems**, by hand or from a template: put components into them, mark them as
  external, and say which systems use a damage scenario, control, goal or claim. The
  graph and the traceability matrix follow the systems you choose.
- An explanation for every risk: the deciding step, the control that holds it
  down, and the way to the cause.
- What-if: switch assumptions, options and controls and see the risks that change,
  before anything is saved.
- A control can limit an attack type or one single attack step. A new limit starts
  where it changes nothing, so no risk drops before you have chosen a level.
- The reasons for impact and feasibility can be shown as a column of the damage and
  threat tables (**Columns**) and edited there.
- Seven complete example projects from different industries, in English and
  Japanese.

### Everyday work

- The whole window in English or Japanese, with its error messages and the names
  of undo steps.
- A menu on every row of the Explorer (right-click, or the **…** button of the selected
  row): open, add, duplicate, remove.
- **Find in page** (⌘F or Ctrl+F) in every table and attack tree, also with a regular
  expression; **back and forward** to the pages and entries you were at (⌘[ and ⌘], or
  Alt+← and Alt+→).
- **Without a mouse, and with a screen reader.** Tab reaches every button, and a ring
  shows where you are. VoiceOver, Narrator and others get the rows with their place
  ("2 of 6"), the table cells with their column and the steps of an attack tree with
  their rating.
- **Large projects.** With 2,000 threats, choosing an entry, an arrow key or an edit
  answers in less than 0.05 seconds on an Apple laptop.
- Hints below a text in plain words; choosing one selects the place it is about.

### Evidence and exchange

- **Security test findings:** import a penetration test as CSV, Excel, SARIF or
  JSON. Findings are linked to threats, controls and requirements, stay a warning
  until they are fixed, and are updated by the retest.
- **A test plan for your penetration tester:** one Excel file with every threat and
  requirement: what to try, the easiest way in, what should stop it. The tester fills in
  the result, and the import links each answer to its threat, controls and requirement.
- Import of Excel workbooks and of Word, PDF and Markdown documents, with their tables;
  exchange of requirements as ReqIF.
- **Reports** as PDF, Word, Excel and HTML in English, Japanese or both. They show the
  bold text, lists, tables and links of your descriptions, attack trees, diagrams and
  figures as pictures, and a footer with the classification and page number. PDF reports
  have bookmarks.
- The Japanese text of a description, for Japanese reports, can be typed in the
  inspector.
- The risk register as CSV; attack trees as SVG.

### AI suggestions

- On a server project, a language model on your own hardware proposes threats,
  damage scenarios and attack paths the analysis does not have yet, each with its
  reason, and writes reasons for the entries that are there. People accept or
  reject every proposal; the model rates nothing.
- **Ask again and get new ideas.** The model knows which ideas you have seen and looks
  elsewhere, for attack paths also at people, physical access and suppliers. Rejected
  ideas do not come back. In our test, on example analyses with entries hidden from the
  model, one look brought back 38% of them and two looks 48%.
- Off until an administrator switches it on in App settings, Administration, and
  only after the model has passed its check on that server.
- Every project counts as restricted, so it never leaves your machines, until an
  administrator says otherwise.

### Working together

- A server on your own machines with password or company sign-in, roles for people
  and groups, one editor at a time, reviews, baselines and an audit trail.
- **Administration** says where the server's backups are made.
- Air-gapped installation from an offline bundle.

### Security

Reviews of the code, the git history and the dependencies before this release found no
leaked secret; the weaknesses they found are fixed here
([docs/security-and-architecture-review.md](docs/security-and-architecture-review.md)).
Files from outside are read with limits, so a damaged or hostile file is refused and
does not stop the app.

- **Servers behind a TLS proxy need `AEGIS_BEHIND_PROXY=1`** and a proxy that sends
  `X-Forwarded-For`; the supplied compose file sets the first.

### Free use

- **Community edition:** every feature of the desktop app without a license file,
  for noncommercial use. Reports say that they were made with it.
