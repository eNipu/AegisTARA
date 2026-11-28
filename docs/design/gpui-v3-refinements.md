# GPUI v3 combined workbench: UI refinements and component adoption

- Date: 2026-11-28
- Status: addendum to `factory/jobs/207-gpui-spec/spec.md` and `docs/design/project-explorer.md` (sections 9a to 9c).
- Mockup bundle verified: `docs/design/mockups/` (`v3 Combined workbench`, screens S1 to S16, plus `canvas.json`).

## TLDR

- Mockup v3 already solves the main v1/Slint chrome problems: one 42 px top bar, dual-mode Explorer (`Project` and `TARA steps`), per-tab breadcrumbs, single-column Inspector with explain-why cards, single-page split Reports view (no 5-step wizard), bottom dock (`Problems`, `Changes`, `Tasks`), and a lower `.status` bar.
- **Zero completed GPUI jobs need a full redo.** The remaining refinements land as small incremental updates to the workbench shell (`182`), inspector (`188`), and table tabs (`189`), and directly shape the unbuilt screen jobs (`187`, `191`, `195`, `203`, `209`, `210` to `213`, `225`).
- Five targeted UI/UX refinements improve v3 before and during implementation: a live operational status bar, strict separation of transient notices from persistent status, loud scope-hazard indicators, consistent table ergonomics, and narrow-viewport split-pane discipline.

## 1. What v3 resolves (reconciled against v1/Slint)

| Area | v3 decision (`docs/design/mockups/`) | Effect on implementation |
|---|---|---|
| Top bar | One 42 px bar (`AegisTARA`, Project chip, Configuration chip, `Go to anything ⌘K`, Undo, Save version, Account menu) | Evolve `workbench.rs` top bar incrementally; no multi-row toolbar |
| Reports (`S14`) | Single-page split view: profile form left, live A4 preview right (`Reports3.dc.html`) | No `Stepper` for Reports; reserve `Stepper` for 3-step `New project` (`S2 Projects3`, job `204`) |
| Inspector | Single-column vertical sections with `Why residual risk` (`S9`), `If switched off` (`S11`), `If you set it to No` (`S6`) | Keep current vertical `InspectorPanel` (`188`); share risk/tone badge styling with tables |
| Explorer (`S3`, `S4`) | Segmented `Project` / `TARA steps` toggle, filter box, system squares, `⇢` / `↳` / `↳•`, counts, lint dots | Implement full dual-mode Explorer in `210-system-folders` |
| Command palette (`S16`) | Grouped Elements / Commands / Base library, `>` commands-only mode, `⌘Enter` open beside | Extend `Workbench` palette progressively |
| Bottom dock (`S3`) | `Problems`, `Changes`, `Tasks`, toggled with `⌘J` (`Overview3.dc.html`) | Build retirement slice (`Problems` + saved/pending `Changes`) in `191-bottom-dock` |
| Settings split (`S15`, `canvas.json`) | Risk-changing knobs live in the tree; Project settings (`S15`) never change risk numbers; App settings (`⌘,`) never belong to a project | Keep `209` (Project settings) and `213` (App settings + Administration) cleanly separated |

## 2. Five UI/UX refinements on top of v3

### 2.1 Live operational status bar

Every v3 screen includes a lower `.status` bar (`● Online · host | Evaluated in 3 ms | 2 errors · 5 warnings | [spacer] | English | Light`). Upgrade it from passive metadata into a clickable operational bar with three zones:

```text
LEFT (Context & Hazards)
  ● Local / Online · target   |   Configuration   |   [⚠ Attacker filter: -N]   |   [🔒 Read-only: reason]

CENTER (Live Risk & Diagnostics — clickable)
  Risk: [H n] [M n] [L n] [VL n]   |   E errors · W warnings   |   Eval X ms

RIGHT (Active Tab & Quick Settings)
  Selection / Filter count   |   Zoom 100% (canvas/schematic)   |   ⌘J Dock   |   EN · Light ▾
```

Rules:
- **Clickable risk badges** jump to or filter the Risk Register / Threats view for that risk level, and show a brief delta indicator when an edit changes the count.
- **Clickable diagnostics (`E errors · W warnings`)** toggle or focus the bottom dock on the **Problems** tab (and open the Problems view until `191` lands).
- **Compact language/theme slot:** combine `English` and `Light` into a single compact trigger (`EN · Light ▾` or appearance toggle) so permanent bottom-right space serves live analysis state (row selection counts, filtered counts, canvas zoom).
- All numbers, counts, and labels come from `aegis-client` — the GPUI view performs no risk calculation.

### 2.2 Separate transient notices from persistent status

In `aegis-workbench`, transient feedback (`note`, pick/drop hints) must never overwrite persistent status (connection/mode, read-only state, diagnostics, risk counts).
- Persistent facts live in the slotted status bar.
- Transient action feedback ("Saved", "Copied 3 rows", "Fill down applied", error messages) appears in a dismissible toast/banner strip above the status bar (adopting `gpui-component` / `gpui-kit` notifications when available).

### 2.3 Loud scope-hazard indicators

Anything that restricts what the analyst can edit or silently alters calculated risk numbers must remain continuously visible:
- **Read-only / lease lock:** prominent warning pill in the top bar and status bar with the exact reason (competing editor name, expired license, hosted read-only snapshot). Never hidden by transient notes.
- **Excluded attacker types (`139c`/`139d`):** amber warning badge when the active Attacker Profile excludes one or more attacker types from evaluation, clicking through to Attacker profile.
- **Non-default configuration:** tinted Configuration chip so the analyst always sees which variant is active.

### 2.4 Consistent table ergonomics across all grids

- **Consistent toggleable filter bar:** every grid (`S7` Assets, `S8` Damage, `S9` Threats, `S11` Controls, `S12` Goals) exposes the same filter workflow (`⌘F` / column filter popovers + active filter chips) and reports `shown / total` and `selected` counts to the status bar.
- **Shared visual primitives:** extract risk/tone pills (`Tone`), badge chips, section headings, and tab breadcrumbs into one shared UI module (`crates/aegis-workbench/src/app/widgets.rs`) so `table_tab.rs`, `inspector.rs`, `panels.rs`, and `workbench.rs` stay visually consistent in light and dark themes.
- **Collapsible symbol legend:** keep the `↳` / `↳•` / `ƒ` / `⇢` / hatch legend available as a compact `?` popover or collapsible strip rather than consuming fixed vertical height on every table tab.

### 2.5 Split-pane density on narrow viewports

Screens with three or more horizontal panes (`S5 SystemItem` Markdown + Schematic, `S10 Inherited` Explorer + Canvas + Inspector + Library, `S14 Reports3` Form + Preview) must stay usable at `1280 × 720` and `900 × 600`:
- On `S10` (attack tree canvas), default the draggable Library pane to a collapsible dock tab beside the Inspector when viewport width is below `1440 px`, and provide a keyboard canvas-focus toggle.
- On `S5` and `S14`, use resizable splits that can collapse one side cleanly.

## 3. `gpui-kit` / `gpui-component` adoption plan

`Cargo.toml` currently pins `gpui-pre = "=0.3.12"` and `gpui-component = "=0.9.1"`. Per `factory/jobs/207-gpui-spec/spec.md` section 5, dependency upgrades stay in their own small job rather than inside a screen job. Meanwhile, workbench chrome wraps widgets behind thin local helpers so upgrading to `longbridge/gpui-kit` (v0.11+ umbrella crate with `StatusBar`, `Breadcrumb`, `Notification`/`ToastStack`, `Tree`, `Table`, `Diff`, `Settings`, `Chart`, `Stepper`, and AccessKit) is drop-in.

| Upcoming job / screen | v3 UI element | Target `gpui-kit` / `gpui-component` primitive |
|---|---|---|
| `182` incremental / Shell polish | Top bar chips, live status bar, toasts | `StatusBar`, `Notification` / `ToastStack`, `Popover` menus, `Breadcrumb` |
| `191-bottom-dock` (`S3`) | Bottom dock (`Problems`, `Changes`, `Tasks`, `⌘J`) | `DockArea` bottom dock + tabbed panel with count badges |
| `210-system-folders` (`S4`) | Dual-mode Explorer tree (`Project` / `TARA steps`) | `Tree` + segmented mode toggle |
| `211-system-templates` (`S6`) | Integration properties, layers, what-if callout | `Switch`, `RadioGroup`, `Alert` / callout card |
| `187-tree-tab`, `212` (`S10`) | Attack tree canvas, node menu, collapsible Library | Custom GPUI canvas + `DockArea` side drawer + status bar zoom control |
| `195-item-tab` (`S5`) | Split live/source Markdown editor (`@` mentions) + Schematic | `Resizable` split + `TextView` / Markdown preview + completion popover |
| `203-embedded-versions` (`S13`) | Version timeline + semantic diff | `diff::Diff` + timeline list |
| `209-gpui-outputs-settings` (`S14`, `S15`) | Single-page report builder + preview; 9-category Project settings | `Resizable` split + `setting::Settings` |
| `213-app-settings` | Zed-style App settings window (`⌘,`) + Administration | `setting::Settings` (search + per-value reset) |
| `204-guided-steps` (`S2`) | 3-step `New project` flow | `Stepper` + modal dialog |
| Overview (`S3`) | Process map cards, Initial -> Residual risk bars | `chart` horizontal bars + `Card` |

## 4. Redo impact on completed GPUI jobs

| Completed job | Full redo? | Targeted follow-up |
|---|---|---|
| `181-shell-spike`, `164/164e`, `219-workbench-transitions`, `208-gpui-sign-in` | No | None |
| `182-workbench-skeleton` | No | Slotted live status bar, toast separation, v3 top-bar chips, read-only / hazard pills |
| `188-inspector` | No | Share `widgets.rs` risk/tone pills; add v3 `Why residual risk` / `If switched off` cards when wired |
| `189-table-tabs` | No | Share `widgets.rs` risk/tone pills; add per-tab breadcrumb and selection/filter telemetry to status bar |
