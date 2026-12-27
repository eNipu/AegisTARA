<div align="center">

# AegisTARA

**Find out how your product can be attacked, and prove what stops it.**

A desktop app for threat analysis and risk assessment (TARA) under the
EU Cyber Resilience Act, ISO/SAE 21434 and UN R155.
It works offline, keeps your data on your computer, and speaks English and Japanese.

[![CI](https://github.com/eNipu/AegisTARA/actions/workflows/ci.yml/badge.svg)](https://github.com/eNipu/AegisTARA/actions/workflows/ci.yml)
[![License: free for noncommercial use](https://img.shields.io/badge/license-free%20for%20noncommercial%20use-2F6DB5.svg)](#free-and-commercial-use)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-B54708.svg)](CONTRIBUTING.md)

[Try it](#try-it) · [What it does](#what-it-does) · [User guide](#user-guide) · [Free and commercial use](#free-and-commercial-use) · [Manual](docs/manual/en.md) · [日本語マニュアル](docs/manual/ja.md)

<img src="site/img/en/tree.png" alt="An attack tree in AegisTARA: three ways to open a museum display case with a forged command, each step rated, with the reason for the result on the right" width="100%">

</div>

## Why

Whoever sells a connected product in the EU needs a documented cybersecurity
risk assessment: the main obligations of the Cyber Resilience Act apply from
11 December 2027, and car makers have asked their suppliers for the same thing
under UN R155 for years.

Most of these assessments live in spreadsheets. They are hard to keep up to
date, nobody can say why a risk is "medium", and a penetration test report ends
up in a different folder. AegisTARA keeps the whole argument in one place, from
the thing you protect to the test that shows it is protected.

## What it does

- **Explains every number.** Each risk comes from a versioned rule set and an
  attack tree. Click it to see which step decides it and which control holds it
  down. The same input always gives the same result.
- **Answers "what if".** What if the guard cannot be trusted, or the Bluetooth
  option is switched on? See which risks change before you change the project.
- **Uses your penetration test.** Import the tester's Excel, CSV, SARIF or JSON
  file. Every finding is linked to the threats and controls it is about, stays a
  warning until it is fixed, and is updated by the retest.
- **Asks what you have missed.** A language model on your own server can propose
  threats, damage scenarios and attack paths that are not in the analysis yet,
  each with its reason. You decide on every one. [More](#ai-suggestions)
- **Writes the report.** PDF, Word, Excel or HTML, in English, Japanese or
  both, with the reasons in it.
- **Brings the rules.** ISO/SAE 21434 with UN R155, the EU Cyber Resilience Act
  (Annex I) and STRIDE are built in as data packs, so a new regulation is a new
  pack and not a new program.
- **Works in a team when you need it.** Run the server on your own machines,
  with company sign-in, roles, reviews, baselines and an audit trail. Your
  analysis never passes through ours: we do not run one.

<table>
<tr>
<td width="50%"><img src="site/img/en/what-if.png" alt="The what-if page: with an assumption switched off, two risks rise to critical"><br><sub><b>What if</b> the night guards cannot be trusted?</sub></td>
<td width="50%"><img src="site/img/en/findings.png" alt="Importing the findings of a penetration test and linking them to a threat and a control"><br><sub>A <b>penetration test</b> becomes evidence in the analysis.</sub></td>
</tr>
</table>

## AI suggestions

The hardest question in an analysis is what is not in it. On a project on your
server, **Find what is missing** asks a language model for threats, damage
scenarios and attack paths nobody has written down yet, and **Improve the
reasons** says why an entry belongs there.

<img src="site/img/en/ideas.png" alt="An attack tree with three proposed attack paths in blue; the panel on the right gives the steps of the first one and why it belongs in the analysis, with the buttons Accept and Reject" width="100%">

- **It runs on your hardware.** The model (Qwen4-35B-A3B, Apache-2.0) runs next to
  your server, on a machine with 32 GB of memory for it or a graphics card with
  24 GB. No project data leaves the server, and there is no cloud provider.
- **People decide, rules calculate.** Every proposal is accepted or rejected by a
  person. The model never rates a risk; that stays with the rule set.
- **It is a second pair of eyes, not an analyst.** We hid entries from finished
  analyses: the model brought back 38% of them when asked once, 48% when asked
  twice. A model judged that, not yet a security analyst. [How it was measured](docs/ai-model-history.md)
- **It is off** until your administrator switches it on.
  [Set it up](docs/deployment.md#local-language-model-optional-d12)

## Try it

Download the app for macOS or Windows from the
[releases page](https://github.com/eNipu/AegisTARA/releases). It is not signed by Apple or
Microsoft yet, so your system stops it the first time:

- **Mac** (Apple Silicon): open the app once, then choose **Open Anyway** in System
  Settings, Privacy & Security.
- **Windows**: choose **More info**, then **Run anyway**.

If the page has no release yet, or to build the app yourself, use
[Rust](https://rustup.rs) 1.100.1 or newer:

```sh
git clone https://github.com/eNipu/AegisTARA.git
cd AegisTARA
cargo run --release --locked -p aegis-workbench
```

On the start screen choose **Open the demo**. It is a complete analysis of an
invented museum display case and the crew that wants the crown inside; the
[demo script](docs/demo-script.md) walks through it in 15 minutes. Six more
complete examples are next to it: EV charging, a solar inverter, a factory
gateway, a smart lock, a payment platform and remote patient monitoring.

No account, no license file, and nothing is sent anywhere.

## User guide

From an empty project to a report. The manual has all nine steps in
[English](docs/manual/en.md#your-first-analysis) and
[Japanese](docs/manual/ja.md#はじめての分析).

<table>
<tr>
<td width="50%"><img src="docs/manual/screenshots/en/item.png" alt="The item definition of the demo: ten components in three trust boundaries"><br>
<b>1. Draw the product.</b> <sub>Choose <b>New workspace…</b> and the rules for your product. On the <b>Overview</b> open <b>Item definition</b>: a box for each device, app and service, and a line for the data between them.</sub></td>
<td width="50%"><img src="docs/manual/screenshots/en/asset.png" alt="The assets of the demo; the Inspector offers Add threat scenario for the selected asset"><br>
<b>2. List what matters.</b> <sub>Add what is worth protecting and what would hurt. Select an asset and choose <b>Add threat scenario</b> for each way it can go wrong.</sub></td>
</tr>
<tr>
<td width="50%"><img src="site/img/en/explain.png" alt="The steps of an attack tree with their ratings, and the reason for the result"><br>
<b>3. Show how the attack works.</b> <sub><b>Create attack tree</b>, add the steps of the attacker and rate each one. The app works out the risk and names the step that decides it.</sub></td>
<td width="50%"><img src="docs/manual/screenshots/en/risks.png" alt="The risk treatment table with the risk before and after the controls"><br>
<b>4. Add controls and decide.</b> <sub>See the risk before and after the controls, try a change with <b>What if</b>, and choose to avoid, reduce, share or retain.</sub></td>
</tr>
</table>

**5. Hand it over.** **Reports** writes the whole argument as PDF, Word, Excel or
HTML. An analysis you already have in Excel comes in with **File** → **Import
from Excel…**.

## Free and commercial use

The source is public and free for every **noncommercial** purpose under the
[PolyForm Noncommercial License 1.0.0](LICENSE): study, research, teaching,
hobby projects, charities and public institutions. The **Community edition** has
every feature of the desktop app and no end date; its reports carry a line that
says so. This is a source-available license, not an open source license in the
sense of the OSI.

**Work for a company or a client needs a commercial license.** It removes the
line from the reports. Prices are public: **[licenses](COMMERCIAL.md)**. You run
AegisTARA yourself: there is no consulting, training or personal support, and you are
free to hire whom you like.

## Documentation

| For | Read |
|---|---|
| Users | [Manual](docs/manual/en.md) ([日本語](docs/manual/ja.md)) · [Demo script](docs/demo-script.md) · [Changelog](CHANGELOG.md) |
| Buyers and auditors | [Security pack](docs/security-pack/README.md) (EN, JA) · [Tool qualification](docs/tool-qualification.md) · [Security policy](SECURITY.md) |
| Administrators | [Deployment guide](docs/deployment.md): Docker Compose, PostgreSQL, company sign-in, air-gapped sites |
| Developers | [Contributing](CONTRIBUTING.md) · [Architecture](docs/current-architecture.md) · [AI models: what was measured](docs/ai-model-history.md) · [Decision records](docs/adr) · [Status and roadmap](docs/status-and-roadmap.md) |

## Take part

Questions, ideas and bug reports are welcome in the
[issues](https://github.com/eNipu/AegisTARA/issues). Good first contributions
are a methodology pack for your industry, content for the attack library, a
translation, or the export of a scanner that the findings import does not read
yet. [CONTRIBUTING.md](CONTRIBUTING.md) says how. Please report a
vulnerability [privately](SECURITY.md).
