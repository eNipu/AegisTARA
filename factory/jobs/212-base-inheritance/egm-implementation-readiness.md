# EGM implementation-readiness review: 212-base-inheritance

Reviewer: `egm-implementation-readiness` (fresh context). Read only: `spec.md`, `plan.json`, `prompts/212a.md` to `212e.md`, `egm-codebase-details.md`. Cargo was not run; the code was not read. Line estimates count source, tests and all three locale files.

Result: **3 blocking, 10 non-blocking.**

## Size against `max_lines`

| Slice | Cap | Estimate | Verdict |
|---|---|---|---|
| 212a | 500 | ~620 (base.rs ~230, client library.rs ~30, templates.rs ~45, model element/library ~35, base_links.rs ~230 with copied helpers, model tests ~50) | over |
| 212b | 600 | ~780 (base.rs ~335, commands ~6, base_status.rs ~200, workbench/panels/inspector ~120, 14 messages x 3 locales ~42, view test ~80) | over |
| 212c | 440 | ~450 (base.rs ~180, commands ~8, base_review.rs ~260) | at the cap, not comfortable |
| 212d | 420 | ~470 (subtree_ops and `add` signature ~50, base.rs rows ~90, apply of Added rows ~110, base_review_added.rs ~220) | over |
| 212e | 480 | ~370 (item_tab ~120, workbench ~60, 12 messages x 3 locales ~36, view test ~150) | fits |

## Blocking

**R-B1. 212a does not fit its 500-line cap (~620).** The new `base.rs` with `base_parts`, `link_ops` and `remove_links_ops`, the Builder path tracking, the derive wiring, the `ItemNode` key and the six `base_links` tests do not fit together. Fix: move the pack node `key` (element.rs is small; library.rs key, demo pack keys, rehash, the three key tests) into its own slice, or raise the cap to about 700 with a reason.

**R-B2. 212b does not fit its 600-line cap (~780).** Fix: split into a client slice (`BaseLink`, `base_links`, `local_value`, `base_info`, `base_marks`, `reset_ops`, `Edit::ResetToBase`, `base_status.rs`) and a GPUI slice (explorer mark, inspector section, locales, `base_inheritance_view.rs`).

**R-B3. 212d does not fit its 420-line cap (~470).** Fix: raise the cap to about 550, or move the component/interface/asset Added rows into a separate slice from the node Added rows.

## Non-blocking

**R-N1. 212c is at its cap (~450 against 440).** Raise it to about 520 so the builder is not pushed to cut tests.

**R-N2. 212a: an empty value is not a valid attribute.** Attribute text must be 1..=256 non-blank chars, but `base_parts` joins properties with `,`, which gives `""` for an asset with no properties (and an absent kind or category may come out as an empty string). Say that an empty value is left out of `values` (absent = none), for 212a's `base_parts` and for the new values 212c writes.

**R-N3. 212a Read first is missing the op and attribute API.** `link_ops` and `remove_links_ops` build `Op::AddElement`, `SetElementAttribute` and `RemoveElement` and must list a generic element's attributes, but `op.rs` (about lines 1323-1357) and the element attribute accessor are not in Read first. Add them with line numbers.

**R-N4. 212b `base_inheritance_view`: "select it" names no API.** Name the workbench call that selects the asset, so the inspector's `base()` is filled (for example the selection method the existing view tests use).

**R-N5. 212e: the row texts in step 2 do not match the English messages in step 3.** Step 2 gives `Update` as "→ <new>" and `Conflict` as "yours <local>, base <new>". Step 3 gives "updates to { $value }" and "changed here to { $local }; the base now says { $value }". Say that the step 3 messages are the ones to use, and which variables each one takes.

**R-N6. 212d: an added component whose interface is Blocked is undefined.** Example: a new component whose interface needs a switch the system has not answered. Say whether the component row is Added (and the blocked interface is skipped and given its own Blocked row) or the whole component is Blocked.

**R-N7. 212b/212c: a part kept from a Removed row reads as "added here".** After 212c applies a `Removed` row, the kept JTAG node has no link, so the tree's `base_info.added` counts it and the tree shows `↳•` with "1 step(s) added here". Either state that this is intended (it is now the user's own) or word the message as "own steps".

**R-N8. 212c: the test name `removed_then_undo_roundtrip` does not match its body.** The body only checks a `save`/`load` round trip. Rename it (`apply_round_trip`) or add the undo check.

**R-N9. Spec criterion 3 and the 212a test disagree on what is checked.** Criterion 3 says the 19 links are checked "with the base values written by hand", but `derive_writes_19_links` checks a sample (one component, one interface, one asset, the threat, node keys, two gates). Align the spec with the prompt, or list all 19 expected rows.

**R-N10. 212b: the inspector line does not match the spec.** 212b gives "From template { $template }, version { $version }", and spec Goal says "From template ECU 1.1.0". Use one form.

## Checked and fine

- Every prompt is self-contained: goal, Read first with line ranges, numbered Do steps, a Do not list matching the `plan.json` allow list, Done when commands matching `plan.json` `checks`, and a stop-and-report path.
- Tests can fail. Expected rows and values are written by hand (counts 19 and 20, labels, keys, row kinds and order, `choices`), and undo is compared byte for byte.
- The 212c, 212d and 212e row orders match each other: matched rows, then Removed, then Added/Blocked. The exception is the 212d expected list (codebase B2). The 212e 3-row expectation (Update, Conflict, Added; choices `[false, false, true]`) follows from 212c plus 212d.
- Slice order and dependencies are sound. Each slice reads only the API that earlier slices define, and 212e forbids changing `aegis_client::base`.
- Commit rule: the prompts ask for a plain commit message with no signature lines, which matches CLAUDE.md.
