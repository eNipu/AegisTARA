# Screenshot capture record for the Workbench manuals (103a)

This file records how the screenshots referenced by [en.md](en.md) and
[ja.md](ja.md) are captured, which source revision and OS they show, and the
owner acceptance walkthrough.

## Capture procedure

1. Check out the Workbench source and record its revision:
   `git rev-parse HEAD` on the branch that ships the manual.
2. On macOS or Windows (the only platforms `aegis-workbench` runs on,
   see `crates/aegis-workbench/src/main.rs`), in a clean demo session with no
   remembered license, launch the current GPUI app from the worktree root:

   ```
   cargo run --locked -p aegis-workbench
   ```

3. Set the UI language through **App settings** (`cmd-app-settings`) →
   **Language** → **Interface language**: choose **English** for the `en`
   screenshots and **Japanese** for the `ja` screenshots. The setting applies
   at the next launch, so quit and relaunch the app after changing it.
4. Capture the app window (not the whole screen) from the authorized graphical
   session, and save each PNG under `docs/manual/screenshots/<locale>/`:

   | File | View |
   |---|---|
   | `start.png` | Start screen with the folder and license fields empty |
   | `overview.png` | The built-in sample's **Overview** tab with the Explorer visible |
   | `attack-tree.png` | The built-in sample's linked attack tree with its content visible |

   To reach the built-in sample, use **Try the sample** on the start screen;
   the project is the in-memory "Sample project". Open **Overview** in the
   Explorer, then open the threat's linked attack tree from the Explorer or
   the threat's **Attack tree** relation.
5. Record the revision and OS below next to each capture set.

## Recorded revision and OS

- Workbench source revision at capture time: `20f0f7c` (branch
  `factory/103-manual-and-samples`, the commit this slice was cut from).
- Intended capture OS: macOS or Windows with an authorized graphical session
  (window capture of the AegisTARA app window).

## Capture status: BLOCKED in the build environment

No genuine captures are committed with this slice. The slice was built in a
headless agent harness with no graphical session, no display, and no shell
access, so `cargo run --locked -p aegis-workbench` could not be launched and no
window capture exists; no owner-supplied window captures were provided either.
Per the slice's stop rule, mockups or generated images are not used as
Workbench screenshots, so `docs/manual/screenshots/` is empty and the
screenshot checks in `crates/aegis-client/tests/manual_samples.rs`
(`manual_links_and_screenshot_files`) fail until the owner runs the procedure
above and commits the six PNGs. Everything else in the manuals (labels, views,
links, walkthrough) is complete and checked.

## Owner acceptance walkthrough (run after the gate, once captures exist)

1. Open both rendered manuals, `docs/manual/en.md` and `docs/manual/ja.md`.
   Compare their images and UI labels with the views indicated in each figure
   caption: the start screen, the built-in sample's Overview with the Explorer,
   and the built-in sample's linked attack tree, in each language.
2. Check screenshot provenance against this file: each PNG must be a window
   capture from the authorized graphical session recorded above (or an
   owner-supplied capture from this procedure), matching the revision and OS.
3. Open all six sample copies: copy each of
   `docs/manual/samples/{en,ja}/{ecu,gateway,telematics}/` to a working
   location, open the copy on the start screen with a valid standalone
   license, and confirm the localized names load.
4. Once per locale, in the opened sample copy, perform the full sequence once:
   follow the threat's relations (asset, damage scenarios, attack tree), read
   the computed risk, make one reversible table edit and undo it, save, close
   back to the start screen, reopen the folder, and preview a report.
