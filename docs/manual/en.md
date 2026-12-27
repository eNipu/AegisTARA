# AegisTARA Workbench manual (English)

This manual walks through one TARA workflow in the AegisTARA Workbench:
opening a sample project, following a threat's relationships, reading the
computed risk, editing, saving, and exporting a report. The last section shows
the same work on a project on your company's server.

New here? Start with [Your first analysis](#your-first-analysis): nine steps from
an empty project to a report.

- Japanese version: [日本語](ja.md)
- Screenshot capture record and owner walkthrough: [capture.md](capture.md)
- Ready-to-open sample projects in this language:
  [ECU sample](samples/en/ecu/) ·
  [Gateway sample](samples/en/gateway/) ·
  [Telematics sample](samples/en/telematics/)

All sample data is fictional: an ECU, a gateway, and a telematics unit with
synthetic scenarios. No real vehicle, network details, or attack instructions
are included.

## Your first analysis

Nine steps from an empty project to a report. The pictures show the finished
demo (**Open the demo** on the start screen), so you can compare. The words on
the screen come from the rules you choose: *Harm* and *Likelihood* below are
*Damage scenario* and *Attack feasibility* under ISO/SAE 21434.

Three things work the same everywhere:

- **+** above a table adds a row. **Double-click** a cell to change it.
- Click a row to see it in the **Inspector** on the right. There you change its
  **Properties**, use its **Actions**, and link it to others under
  **Relations** with the small arrow button.
- **Undo** takes back every step, and **Problems** at the bottom says what is
  still missing. Whether the analysis is right stays your judgement.

**1. Create the project.** On the start screen choose an empty folder, press
**New workspace…** and pick the rules for your product, for example the EU
Cyber Resilience Act.

**2. Draw the product.** On the **Overview**, click **Item definition**.
**Component** adds a box: one for each device, app or service. Select a box and
use **Connect** to draw the data that flows to another one, and **Trust
boundary** to frame what belongs together. The **Text** page is for the
description, the scope and the assumptions.

![The item definition: ten components in three trust boundaries, connected by data flows](screenshots/en/item.png)

**3. List what is worth protecting.** On the **Overview**, click **Assets and
threats**. Add one row for each asset: a command, a key, a record, a service.
Choose which **Properties** matter, for example *Authenticity*, and link the
**Component** it lives in.

**4. Say what would hurt.** On the **Overview**, click **Impact**. Describe what happens to people
and to the business: "A stranger opens the door", not "the server is hacked".
Rate the impact, and write the reason in the Inspector.

**5. Add the threats.** Select an asset and choose **Add threat scenario** under
**Actions**. Give the threat a name and a category, and link it to its
**Harms**. Add the threat from its asset, because the asset of a threat cannot
be changed later.

![The assets table with one asset selected; the Inspector shows its properties, the action Add threat scenario, and its links](screenshots/en/asset.png)

**6. Show how the attack works.** Select the threat and choose **Create attack
tree**. **+ Step** adds what the attacker has to do; **+ OR** groups ways of
which one is enough, **+ AND** things that are all needed. Select each step and
rate how likely or how hard it is. The app works out the rest of the tree, and
**Explain why** names the step that decides.

![An attack tree with three ways to open a display case; each step is rated and the easiest way left is drawn thick](../../site/img/en/tree.png)

**7. Add the controls.** Three links make a control count:

- the attack step says what it **Goes through** (a component or an interface)
  and its **Attack type**;
- the control, in the table **Security controls**, is **Applied to** the same
  component or interface;
- the control has a limit for that attack type: **Limit another attack type**,
  then the level that is left for the attacker.

Set the **Status** to *Planned* or *Implemented*. *Risk after controls* now
drops where the control helps, and nowhere else.

**8. Decide.** On the **Overview**, click **Risk and treatment** and choose the **Treatment** of each
threat: *Avoid*, *Reduce*, *Share* or *Retain*. Not sure? **What if** shows which
risks move before you change the project.

![The risk treatment table: every threat with its risk before and after the controls and the decision](screenshots/en/risks.png)

**9. Save and report.** **Save** writes the folder. In **Reports** choose the
language and the sections, and export as PDF, Word, Excel or HTML (section 7).

Your analysis is in a spreadsheet already? **File** → **Import from Excel…**
shows a preview before it adds anything.

## 1. The start screen

When the app starts, the start screen offers three ways in: a project folder
on this computer, a look around without a license, and a company server:

![Start screen of the AegisTARA Workbench with the folder and license fields empty](screenshots/en/start.png)

*Figure 1 — Start screen: under On this computer the folder and license fields are empty, with Browse…, Open and New workspace…; under Look around first, Open the demo and Try the sample; and the Company server column.*

**On this computer**

- **Project folder**, with **Browse…**, picks the folder of the project.
- **License file** is for commercial work. Leave it empty to use the free
  **Community edition**: it can do everything, it is for noncommercial use, and
  every report it makes says so.
- **Open** opens the project folder. The folder and license are remembered, so
  the next start screen is prefilled.
- **New workspace…** creates a new empty workspace in an empty folder you
  choose, and asks *Which rules apply to the product?* (for example ISO/SAE
  21434 with UN R155, or the EU Cyber Resilience Act).

**Look around first. No license needed.**

- **Open the demo** opens *Midnight at the Museum*, a complete EU Cyber
  Resilience Act analysis of a connected display case, with a rated attack
  tree for every threat.
- **Try the sample** opens the *Vehicle gateway* sample, a small analysis under
  ISO/SAE 21434 and UN R155. The project is called "Sample project" and is
  fully editable; when you close it with unsaved changes, the app offers
  **Save As…** to give the copy a folder on disk.

**Company server** is described in section 8.

## 2. Three different languages

The Workbench has three independent language settings:

- **Interface language (UI):** *App settings* → *Language* → *Interface
  language*: *Follow system*, *English*, or *Japanese*. It changes the menus
  and labels, and applies at the **next launch** — quit and reopen the app
  after changing it.
- **Project text:** the language you write the project's own text in (names of
  components, assets, damage scenarios, threats, tree nodes). The shipped
  samples are written in their folder's language: the folders under
  `samples/en/` are English, the folders under `samples/ja/` are Japanese.
  Project settings → *Languages* shows the project's content languages.
- **Report language:** chosen per report profile in **Reports** (*English*,
  *Japanese*, or *Bilingual*). It is independent of the UI language.

## 3. Open a sample copy

1. Copy an entire sample folder, for example
   [samples/en/ecu](samples/en/ecu/), to a working location (Finder/Explorer:
   copy the whole `ecu` folder, not just single files). A workspace is the
   whole folder: `aegis.json`, `systems/`, and `shared/`.
2. On the start screen, enter the copied folder path (or use **Browse…**),
   leave **License file** empty or choose yours, and click **Open**.
3. The project opens with the copied folder as its workspace; edits are
   written back into the copy when you **Save**.

You can also start without a folder: click **Try the sample** to work in the
built-in "Sample project" in memory, then use **Save As…** to store a copy in a
folder of your choice.

## 4. The Explorer and a threat's relationships

The Explorer on the left lists the project: **Overview**, **Item definition**,
**Systems**, **Risk treatment**, and more. Use *Show or hide the explorer* to
open or close it, and *Filter the explorer* to narrow the tree by name.

![Overview of the built-in sample project with the Explorer visible](screenshots/en/overview.png)

*Figure 2 — The built-in "Sample project" opened via Try the sample: the Overview tab with the Explorer on the left.*

Open the **Threats** page and select the threat. Its relations lead to the rest
of the analysis:

- **Asset** — the asset the threat targets (for example "Brake request"), which
  in turn shows its **Component** (for example "Brake ECU").
- **Damage scenarios** — the linked damage (for example "Delayed braking") with
  its impact ratings.
- **Attack tree** — the linked tree (see Figure 3).

![The built-in sample's linked attack tree with its content visible](screenshots/en/attack-tree.png)

*Figure 3 — The built-in "Sample project"'s attack tree linked to its threat: a single OR root with one rated child step, content visible.*

### Find something, and go back

- **Find in page** (⌘F on a Mac, Ctrl+F elsewhere) opens a search line over the
  open table or attack tree. A table shows only the rows that match, by ID, name
  or any other text in the row. In an attack tree, **Enter** goes from one
  matching step to the next. The **.\*** button reads the text as a regular
  expression. **Escape** closes the line and shows everything again.
- **Back** and **Forward**, the arrows at the top right, return to the page and
  the entry you were at before (⌘[ and ⌘] on a Mac, Alt+← and Alt+→ elsewhere).
  A page you closed in the meantime opens again.

### Without a mouse, and with a screen reader

- ⌘⇧E (Ctrl+Shift+E elsewhere) goes to the Explorer. The arrow keys move through
  it, and **Enter** opens a page and takes you into it. In a table the arrow keys
  go from cell to cell, in an attack tree from step to step.
- **Tab** goes on to the next button or field, Shift+Tab back. A blue ring shows
  where you are. **Enter** or **Space** presses the button.
- A screen reader such as VoiceOver or Narrator reads the rows of the Explorer,
  the cells of a table with the name of their column, and each step of an attack
  tree with its place, its rating and whether it is on the deciding path.
- Not named yet: the small icons that belong to the frame of the panels, such as
  **…** and the cross that closes a tab. Closing works with ⌘W or Ctrl+W.

### Systems, and the menu of a row

A right-click on a row of the Explorer, or the **…** button of the selected row,
shows what can be done there: open it, add an element to a folder, duplicate or
remove an element.

- **New system** on the project or on **Systems** adds an empty system. Type its
  name in the inspector and press Enter.
- Select a system to rename it, to add a component, or to mark it as external:
  an external system is only context and gets no full analysis.
- Select a component to choose its **System**, or *Not set* to take it out. A
  component inside another one follows it.
- Damage scenarios, controls, goals and claims belong to the whole project.
  **Used by systems** in the inspector says which systems need them.
- Removing a system keeps its components; they are then in no system.

### A control for one attack step

Usually a control limits every step with a certain kind of attack on the
component it protects. When it helps against one step only, select the step and
choose **Limit this step with a control**. The limit starts at the highest
feasibility, where it changes nothing; set how far the control brings the step
down.

### The Japanese text of a description

In a Japanese window, the inspector shows **Description in Japanese reports**
under a description. Japanese reports print this text; without it they print the
description as it is.

## 5. Reading the computed risk

The **Risks** page lists every threat with its worst computed risk. The risk is
computed from the linked damage scenario's impact rating and the attack tree's
evaluated feasibility (the rated step under the OR root), through the
methodology's risk matrix. In the sample copy this is shown per threat; no risk
is computed for unrated steps or unlinked trees.

## 6. A reversible edit, undo, save, reopen

1. In a table (for example **Risks** or **Threats**), double-click a cell,
   change the value (for example the **Treatment** of a threat), and confirm the
   edit.
2. **Undo** takes the change back; **Redo** applies it again. Every edit is one
   undo step.
3. **Save** writes the changes into the sample copy's folder.
4. **Back to Start** closes the project; on the start screen the remembered
   folder and license are prefilled, so **Open** reopens the same copy with the
   saved content.

### Parties and conditions

**Responsible parties** in the Explorer, or the command **Parties and
conditions**, opens the lists a project shares: glossary, related documents,
responsible parties and conditions. **Add row** adds a customer or supplier;
click its role to set it. The parties can then be chosen as responsible for a
cybersecurity goal or claim. Removing a party also takes it off the goals and
claims that name it, as one undo step.

### A test plan for the tester

Before the test, open **Reports** and choose **Test plan**. The Excel file has one
row for each threat, worst risk first, and for each requirement: what to try, the
easiest way in you know of, what should stop it, and what it leads to. What does not
apply is left out, and so are other systems when you chose one on the tab.

The tester sets **Status** in each row they tried: *Vulnerable* when the attack
worked, *Passed* when it did not, *Unclear* when they could not say. They add
severity, description and evidence in the same row. Rows that still say *Not tested*
are left out of the import. The **TARA ID** column links each answer to its threat,
controls and requirement, so please leave it as it is.

### Findings of a security test

When a penetration tester has looked at the product, **File** → **Import test
findings…** reads the result: a CSV file, an Excel workbook, or the SARIF or
JSON file of a scanner. Only a **Title** column is required; **ID**, **Status**,
**Severity**, **Description**, **Recommendation**, **Evidence** and **TARA ID**
are used when they are there.

1. The tab lists each finding with what the import does. Click a finding to
   read the tester's words and to choose what it is **About**: the threats,
   controls and requirements it concerns. IDs in the **TARA ID** column, for
   example `T02 SC08`, are chosen already.
2. Clear the check mark of a finding you do not want, and choose **Import**.
   Each finding becomes a verification record; the import is one undo step.
3. A finding that is **Still there** is a warning in the problems list, at the
   threat it is about. The import does not change the risk: rate it with the
   finding in mind.
4. After the fix, import the tester's second file. Findings with the same ID
   update their records, and each record keeps its history with the date and
   the fingerprint (SHA-256) of every file.

Two testers can use the same numbers. The tab then says that the record has
another title: clear that finding, or give it another ID in the file. The
reports list all records under **Security tests**. To try it, open the demo and
import [report-en.csv](samples/findings/report-en.csv), then
[retest-en.csv](samples/findings/retest-en.csv).

## 7. Previewing and exporting a report

Open **Reports**, choose the report language (*English*, *Japanese*, or
*Bilingual*), and read the preview summary of the project: risk counts, the
risk register, and the attack tree summary. The preview is rebuilt from the
project after every edit. On the same tab you choose which sections to print,
which systems the report covers, and a classification mark.

The export buttons write the report as **HTML**, **PDF**, **DOCX** (Word) or
**XLSX** (Excel), the risk register as **CSV**, or a **Test plan** for the tester
(see section 6). Each asks where to save the file. PDF, Word and HTML show the
logo, the attached figures and the attack trees as pictures, and descriptions
with their bold text, lists and tables; a link is followed by its address. The
classification mark is on every page. For a project on a company server, each
export is recorded in the server's event log.

## 8. Working on a company server

If your company runs an AegisTARA server, its administrator gives you its
address and tells you how to sign in.

1. On the start screen, under **Company server**, enter the **Server address**
   and click **Connect**. Leave **Connection** on **Automatic** unless the
   administrator says otherwise.
2. Sign in with **Log in with company account**, or with a **User name** and
   **Password** if your company uses them. With a password, **Keep me logged
   in** keeps the login in the operating system's keychain.
3. **Projects** lists the projects you may open. **Open** opens one;
   **Create project** makes a new one with the name you type.
4. A project opens read-only, showing the version saved on the server. Choose
   **Edit** to take the edit lock: one person edits a project at a time, and
   the others see who is editing. Your changes go to the server as you work;
   undo and redo work as in section 6.
5. **Stop editing** saves what is still pending and gives the lock back.
   **Reload** shows the newest saved version. **Sign out** ends the session.

If the connection drops while you edit, the app keeps your pending changes and
sends them when the server is back; if a change cannot be confirmed, the app
says so before you close the project.

### Suggestions from a language model

If your administrator has switched the AI suggestions on, a server project has
more buttons. The language model runs on your company's own server; no project
data leaves it.

1. Choose **Edit**, then open the threat scenarios or the damage scenarios and
   click **Find what is missing**. In an attack tree the button is **Suggest
   steps**. The answer takes up to a minute.
2. **Review suggestions** lists the ideas. Each has a title, what happens, and
   **Why it belongs here**.
3. **Accept** adds the idea to the analysis, **Reject** drops it. An accepted idea
   is not rated: rate it yourself, as you would your own. One Undo takes it out
   again.
4. **Ask again** with the same button when you want more. The model then looks
   elsewhere: ideas you have seen do not come back, and those you have not decided
   on stay in the list. Expect more to reject than the first time.
5. **Improve the reasons** proposes a reason for the entries that are there. It
   goes below your own words and changes none of them.

The model is a second pair of eyes. It misses things and is sometimes wrong, so
read each reason against your product before you accept it.

For administrators: the switch is in **App settings**, **Administration**, under
**AI suggestions**. The [deployment guide](../deployment.md#local-language-model-optional-d12)
says how to add the model to the server.

## Practice with the named sample folders

Repeat the whole sequence in a copy of each shipped sample:
[ECU sample](samples/en/ecu/), [Gateway sample](samples/en/gateway/), and
[Telematics sample](samples/en/telematics/). Each folder holds one item
component, one asset, one rated damage scenario, one threat linking the asset
and the damage, and one linked attack tree with a single OR root and one rated
child step.
