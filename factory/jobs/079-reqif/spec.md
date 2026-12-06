## Title

Complete ReqIF exchange for local projects

## Design Reference

- `docs/requirements.md:247` (INT-01) and `docs/requirements.md:37` (G31)
- `docs/design/workbench-breakdown.md:197` (keep the ReqIF client implementation)
- `docs/decisions.md:151-155` (D18, offline ReqIF exchange)
- `docs/engineering-standards.md:27-73` (P7 and desktop performance budgets)
- `crates/aegis-client/src/reqif.rs` and `crates/aegis-workbench/src/app/commands.rs` (exchange and command entry points)

## Problem & Goal

The ReqIF codec exists, but users need a way to exchange files with suppliers and customers from the workbench. The two File commands make that exchange possible offline. Fixtures from two distinct ALM exporters catch format differences that a self-round-trip cannot detect. A bounded read and a single undo step let users reject a bad file or reverse a successful import without repairing individual entries (P7).

## Acceptance Criteria

1. Fixtures from two distinct ALM exporters exercise nonempty import, names and text, stable external IDs, a no-op re-import, and export of the same IDs. Across the two fixtures, check at least one supported relation against the original endpoints. Record exporter provenance and redistribution rights alongside the fixtures. Run `cargo test --locked -p aegis-client --test reqif`.
2. The workbench exposes **Import ReqIF…** and **Export ReqIF…** in File and the command palette with translated labels and tooltips. On macOS or Windows run `cargo test --locked -p aegis-workbench --test command_wiring` and `cargo test --locked -p aegis-client --test command_table --test palette`.
3. Importing a selected UTF-8 ReqIF file applies at most 1,024 changes as one undoable edit and reports added, updated, skipped and shortened counts. Cancellation, read failure, invalid files, stale workspace state and read-only or hosted import leave the project untouched. The file reader consumes at most 16 MiB plus one byte. Parser limits remain 500,000 XML nodes and 5,000 objects, and DTDs remain forbidden. Run `cargo test --locked -p aegis-client --test reqif` and, on macOS or Windows, `cargo test --locked -p aegis-workbench --lib app::reqif_exchange::tests`.
4. Export writes the current local project to the selected `.reqif` file with the existing atomic private writer and reports write failures. Test the file contents and that cancellation or a refused destination leaves existing data intact. Run `cargo test --locked -p aegis-workbench --lib app::reqif_exchange::tests` on macOS or Windows.

## Out of scope

Hosted project exchange, live connectors, compressed ReqIF archives, a mapping or preview screen, and changes to workspace or snapshot formats.

## Decisions

- Use the existing File menu and palette for both actions so exchange is discoverable in the native workbench.
- Permit export from a read-only local project because it does not edit the project. Apply imports only to editable local projects so the existing local edit and undo path is sufficient.
- Run exchange I/O and XML work in the background. Discard an import if its workspace changes while the exchange is pending so it cannot overwrite a concurrent edit.
- Prefer Polarion and IBM DOORS Next for fixtures. Allow Jama Connect or codebeamer if they supply verifiable exports with redistribution permission. Publish only verified redistributable examples or synthetic examples actually exported by those tools and eligible for redistribution.
