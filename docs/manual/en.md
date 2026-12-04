# AegisTARA Workbench manual (English)

This manual walks through one local TARA workflow in the AegisTARA Workbench:
opening a sample project, following a threat's relationships, reading the
computed risk, editing, saving, and previewing a report.

- Japanese version: [日本語](ja.md)
- Screenshot capture record and owner walkthrough: [capture.md](capture.md)
- Ready-to-open sample projects in this language:
  [ECU sample](samples/en/ecu/) ·
  [Gateway sample](samples/en/gateway/) ·
  [Telematics sample](samples/en/telematics/)

All sample data is fictional: an ECU, a gateway, and a telematics unit with
synthetic scenarios. No real vehicle, network details, or attack instructions
are included.

## 1. The start screen

When the app starts, the start screen asks for a project folder and a license
file:

![Start screen of the AegisTARA Workbench with the folder and license fields empty](screenshots/en/start.png)

*Figure 1 — Start screen: the folder and license fields are empty; the buttons are Browse…, Open, New workspace…, and Try the sample.*

- **License file** with **Browse…** picks the standalone license file.
- **Open** opens the project folder with that license. The folder and license
  are remembered, so the next start screen is prefilled.
- **New workspace…** creates a new empty workspace in a chosen folder.
- **Try the sample** opens the built-in in-memory sample project without any
  license. It is called "Sample project" and is fully editable; when you close
  it with unsaved changes, the app offers **Save As…** to give the copy a
  folder on disk.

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
  *Japanese*, or *English and Japanese*). It is independent of the UI language.

## 3. Open a sample copy with a license

1. Copy an entire sample folder, for example
   [samples/en/ecu](samples/en/ecu/), to a working location (Finder/Explorer:
   copy the whole `ecu` folder, not just single files). A workspace is the
   whole folder: `aegis.json`, `systems/`, and `shared/`.
2. On the start screen, enter the copied folder path (or use **Browse…**),
   choose your **License file** with **Browse…**, and click **Open**.
3. The project opens with the copied folder as its workspace; edits are
   written back into the copy when you **Save**.

Without a license file you can still practice: click **Try the sample** to
work in the built-in "Sample project" in memory, then use **Save As…** to
store a copy in a folder of your choice.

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

## 5. Reading the computed risk

The **Risks** page lists every threat with its worst computed risk. The risk is
computed from the linked damage scenario's impact rating and the attack tree's
evaluated feasibility (the rated step under the OR root), through the
methodology's risk matrix. In the sample copy this is shown per threat; no risk
is computed for unrated steps or unlinked trees.

## 6. A reversible edit, undo, save, reopen

1. In a table (for example **Risks** or **Threats**), click a cell, change the
   value (for example the **Treatment** of a threat), and confirm the edit.
2. **Undo** takes the change back; **Redo** applies it again. Every edit is one
   undo step.
3. **Save** writes the changes into the sample copy's folder.
4. **Back to Start** closes the project; on the start screen the remembered
   folder and license are prefilled, so **Open** reopens the same copy with the
   saved content.

## 7. Previewing a report

Open **Reports**, choose the report language (*English*, *Japanese*, or
*English and Japanese*), and read the preview summary of the project: risk
counts, the risk register, and the attack tree summary. The preview is rebuilt
from the project after every edit.

## Practice with the named sample folders

Repeat the whole sequence in a copy of each shipped sample:
[ECU sample](samples/en/ecu/), [Gateway sample](samples/en/gateway/), and
[Telematics sample](samples/en/telematics/). Each folder holds one item
component, one asset, one rated damage scenario, one threat linking the asset
and the damage, and one linked attack tree with a single OR root and one rated
child step.
