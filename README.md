<div align="center">

# AegisTARA

**Find out how your product can be attacked, and prove what stops it.**

A desktop app for threat analysis and risk assessment (TARA) under the
EU Cyber Resilience Act, ISO/SAE 21434 and UN R155.
It works offline, keeps your data on your computer, and speaks English and Japanese.

[![CI](https://github.com/eNipu/AegisTARA/actions/workflows/ci.yml/badge.svg)](https://github.com/eNipu/AegisTARA/actions/workflows/ci.yml)
[![License: free for noncommercial use](https://img.shields.io/badge/license-free%20for%20noncommercial%20use-2F6DB5.svg)](#free-and-commercial-use)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-B54708.svg)](CONTRIBUTING.md)

[Try it](#try-it) · [What it does](#what-it-does) · [Free and commercial use](#free-and-commercial-use) · [Manual](docs/manual/en.md) · [日本語マニュアル](docs/manual/ja.md)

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

## Try it

There is no installer yet; the first release is being prepared. Until then,
build it from source on macOS or Windows with [Rust](https://rustup.rs)
1.100.1 or newer:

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

## Free and commercial use

The source is public and free for every **noncommercial** purpose under the
[PolyForm Noncommercial License 1.0.0](LICENSE): study, research, teaching,
hobby projects, charities and public institutions. The **Community edition** has
every feature of the desktop app and no end date; its reports carry a line that
says so. This is a source-available license, not an open source license in the
sense of the OSI.

**Work for a company or a client needs a commercial license.** It removes the
line from the reports and includes support. Prices are public:
**[licenses and services](COMMERCIAL.md)**. We also carry out a complete TARA for
one product at a fixed price.

## Documentation

| For | Read |
|---|---|
| Users | [Manual](docs/manual/en.md) ([日本語](docs/manual/ja.md)) · [Demo script](docs/demo-script.md) · [Changelog](CHANGELOG.md) |
| Buyers and auditors | [Security pack](docs/security-pack/README.md) (EN, JA) · [Tool qualification](docs/tool-qualification.md) · [Security policy](SECURITY.md) |
| Administrators | [Deployment guide](docs/deployment.md): Docker Compose, PostgreSQL, company sign-in, air-gapped sites |
| Developers | [Contributing](CONTRIBUTING.md) · [Architecture](docs/current-architecture.md) · [Decision records](docs/adr) · [Status and roadmap](docs/status-and-roadmap.md) |

## Take part

Questions, ideas and bug reports are welcome in the
[issues](https://github.com/eNipu/AegisTARA/issues). Good first contributions
are a methodology pack for your industry, content for the attack library, a
translation, or the export of a scanner that the findings import does not read
yet. [CONTRIBUTING.md](CONTRIBUTING.md) says how. Please report a
vulnerability [privately](SECURITY.md).
