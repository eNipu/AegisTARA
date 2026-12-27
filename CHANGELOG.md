# Changelog

What changed for the people who use AegisTARA, newest first. Decisions behind the
changes are in [docs/adr](docs/adr).

## Not released yet

- **Build systems by hand.** Add, name, mark as external and remove a system without a
  template; put a component into a system or take it out; say which systems use a damage
  scenario, control, goal or claim.
- **A menu on every row of the Explorer** (right-click, or the **…** button of the selected
  row): open, add, duplicate, remove.
- A control can limit one single attack step. A new limit, also one for an attack type,
  starts where it changes nothing, so no risk drops before you have chosen a level.
- **Find in page** (⌘F or Ctrl+F) in every table and attack tree, also with a regular
  expression.
- **Back and forward** to the pages and entries you were at (⌘[ and ⌘], or Alt+← and Alt+→).
- **The whole app without a mouse, and with a screen reader.** Enter in the Explorer opens a
  page and takes you into it, Tab reaches every button, and a ring shows where you are.
  VoiceOver, Narrator and others get the rows with their place ("2 of 6"), the table cells
  with their column and the steps of an attack tree with their rating.
- **Large projects feel like small ones.** With 2,000 threats, choosing an entry, an arrow key
  or an edit answered after 0.2 to 0.6 seconds; now after less than 0.05. The header of a
  table stays in place while you scroll, the arrow keys scroll along, and the Explorer shows
  the row of the page you open.
- An open project needs less memory, on the server too: about 15% for an ordinary one, up to
  45% for one with very many short entries. Fixed: opening a file with very many attack
  trees and review marks took far too long.
- **Importing documents works far more often and more exactly.** About half of our own Markdown
  files were refused before; now every one comes in. Text from a PDF has fewer broken
  paragraphs, and footnote marks no longer stick to words.
- The hints below a text are in plain words, and choosing one selects the place it is about.
  Fixed: links to numbered headings were reported as broken.
- **Reports show the formatting of your descriptions.** Bold, lists, tables and links look
  like that in Word, PDF and HTML, instead of being printed as `**` and `|` marks. A link
  shows its address, so it is still there on paper.
- PDF reports have bookmarks, and a heading stays on the page of its drawing.
- **Japanese reports are easier to read.** The PDF uses the normal and bold weight of the
  font instead of its thinnest, lines break where Japanese allows it, and long names stay
  inside the boxes of attack trees and diagrams, in the app too.
- Fixed: the shield of a control was printed as "?" in attack trees of reports, and lines
  ran through the names of data flows.
- The list of figures in a report names the element a figure belongs to; it printed an
  internal key.
- Fixed: closing a server project with **Don't save** while the network was down could still
  save the change, if the network came back within seconds.
- The server takes up the result of a new check of the language model without a restart.
- **Administration** says where the server's backups are made.
- The icons above and below the Explorer have names. Fixed: the keyboard icon did nothing;
  it now shows the shortcuts.
- Fixed: choosing a step from the problems list or a link, while its attack tree was already
  open, did not show the step.
- **A test plan for your penetration tester.** One Excel file with every threat and
  requirement: what to try, the easiest way in, what should stop it. The tester fills in the
  result, and the import links each answer to its threat, controls and requirement.
- Excel files open with a fixed header row, columns as wide as their text, and wrapped lines.
- Fixed: Excel files could not be opened by the Python library `openpyxl` (and pandas),
  because the part with the cell styles was incomplete.
- A finding whose test did not get through is now called **Passed** in the import too, as in
  the reports.
- The traceability matrix follows the chosen systems, as the graph already did.
- The reasons for impact and feasibility can be shown as a column of the damage and threat
  tables (**Columns**) and edited there.
- A figure can be attached to the item description or the scope.
- Report settings name damage scenarios and goals in the words of your method.
- The Japanese text of a description, printed in Japanese reports, can be typed in the
  inspector.
- **AI suggestions: ask again and get new ideas.** The model knows which ideas you have
  seen and looks elsewhere, for attack paths also at people, physical access and
  suppliers. Rejected ideas do not come back; ideas you have not decided on stay in the
  list. In our test two looks brought back 48% of the hidden entries, one look 38%.
- The search for missing threats starts with the assets and kinds of attack that no threat
  covers yet.
- The server, not the app, says how confidential a project is for the AI suggestions. Every
  project counts as restricted, so it never leaves your machines, until an administrator
  says otherwise.
- **Word reports you can hand over.** Landscape A4 with real tables, headings, a footer
  with the classification and page number, and the logo, figures and attack trees as
  pictures. Before, tables came out as lines of `|` characters, pictures were missing and
  names such as `CAN_RX_Buffer` lost their underscores.
- **Tables in imported Word and PDF files arrive.** Before, each became the word `[TABLE]`.
  A merged cell is repeated in every row it covers.
- Figures in PDF reports show everything that is in the SVG file, also text and arrows, keep
  their proportions and use the width of the page. In HTML reports they are no longer shrunk
  to the height of a logo.
- Fixed: an SVG figure with an unusual colour closed the app during the PDF export.
- Fixed: **Format** turned HTML such as `<br>` into code. A text with HTML in it now stays as
  it is.
- Excel files are smaller, about a third of their former size for our sample project.
- Fixed: in the inspector, a name or text being edited had no room and could not be read;
  **Add** for a CWE or CAPEC reference showed no field at all; after Enter the keyboard
  shortcuts did nothing until the next click. Escape now cancels.
- Fixed: now and then a threat text was missing from the AI's answer. Asked to write one
  text again, the model wrote all of them into it, and the check refused that.

## 1.0.0 (2026-12-26): the first release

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

### Security

A review of the code, the git history and the dependencies before this release
found no leaked secret and seven weaknesses, all fixed here
([docs/security-and-architecture-review.md](docs/security-and-architecture-review.md)):

- High: a service token could do what its account may do, not only what its scopes
  and projects allow.
- Medium: behind a TLS proxy, wrong passwords from one place could block password
  login for everybody. **Servers behind a proxy need `AEGIS_BEHIND_PROXY=1`** and a
  proxy that sends `X-Forwarded-For`; the supplied compose file sets the first.
- Low: the last owner of a project could be given a smaller role; changes to the
  language model settings were not in the event log; the release build could read
  the update key in a step that also ran code of dependencies; secret files were
  written by three copies of the same code; `rustix` and `heapless` had published
  weaknesses.

### Free use

- **Community edition:** every feature of the desktop app without a license file,
  for noncommercial use. Reports say that they were made with it.
