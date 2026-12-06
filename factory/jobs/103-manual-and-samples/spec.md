## Title

English and Japanese Workbench manuals and automotive sample projects

## Design Reference

- `docs/requirements.md:324`, NFR-07, user manual in English and Japanese.
- `docs/engineering-standards.md:27`, sections 1 and 2, especially P7.
- Current UI and storage entry points in `crates/aegis-workbench/src/app/start.rs`, `crates/aegis-workbench/src/app/files.rs`, `crates/aegis-workbench/src/app/app_settings_preferences.rs`, and `crates/aegis-client/src/folder.rs`.
- Deliver the manuals at `docs/manual/en.md` and `docs/manual/ja.md`, the captures under `docs/manual/screenshots/{en,ja}/`, the capture record at `docs/manual/capture.md`, and the workspace folders at `docs/manual/samples/{en,ja}/{ecu,gateway,telematics}/`.

## Problem & Goal

English- and Japanese-speaking analysts need a guide that matches the shipping Workbench and realistic practice material they can open locally. Under P7, localized walkthroughs reduce onboarding and support time, real captures help readers identify the controls, and editable examples teach the connection between item definition and risk without using customer data. A small integration test verifies the published files against the normal folder loader so storage changes surface before a release.

## Acceptance Criteria

1. Both manuals link to each other, to all three workspace folders in their language, and to their own start, overview, and attack-tree PNGs, with localized captions and alt text. The English and Japanese walkthroughs each cover opening a copy with a valid standalone license, trying the in-memory sample, selecting the UI language, navigating the Explorer, following a threat through asset, damage, and attack tree to risk, making and undoing a reversible change, saving and reopening a copy, and previewing a report. Check: `cargo test --locked -p aegis-client --test manual_samples manual_links_and_screenshot_files` and the owner walkthrough below.
2. The six shipped folders open through `WorkspaceFolder::open` using the built-in ISO/SAE 21434 and UN R155 methodology. Each contains one localized item component, one asset, one rated damage, one threat linked to the asset and damage, and one linked attack tree with a rated step and a computed inherent risk. The three types use distinct fictional scenarios. The test checks expected localized names and relationships from fixed expectations, plus an error-free model lint. Check: `cargo test --locked -p aegis-client --test manual_samples shipped_samples_open_and_evaluate`.
3. Six captures come from the current GPUI Workbench and show the clean start screen, the built-in sample overview, and its linked attack tree in the corresponding UI language. The capture record gives the app revision, OS, paths, and reproduction steps. The automated check covers linked nonempty PNGs with valid headers and dimensions. The owner opens both rendered manuals, compares the PNGs and labels with the indicated Workbench views, and follows both walkthroughs against sample copies, including the edit, undo, save, reopen, and report preview.
4. The workspace gate passes. Check: `scripts/ci.sh`.

## Decisions

- Use two Markdown pages and three language-specific workspace copies per locale so the opening workflow and user-authored labels are available in either language without app changes.
- Use the existing no-license in-memory sample for the three screenshot views so capture is reproducible with clean settings and without showing a customer name or license path.
- Keep the work in one slice because the documentation, screenshots, example data, and test deliver a single walkthrough with zero counted production lines.
- Make the visual walkthrough an owner acceptance check after the builder gate. The builder can capture from an authorized graphical session or use owner-supplied captures made by the documented procedure. Real captures are required before the slice commits.

## Out of scope

App UI or engine changes, distribution or installer changes, changes to the built-in sample, new storage or translation formats, server administration and product security pack documentation, and claims that the examples establish compliance.
