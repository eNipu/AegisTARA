VERDICT: PASS
## For the owner
What changed: The Versions tab of a project folder gets "Compare with now" and "Restore…".
Compare lists what changed since the chosen version and updates as you edit. Restore asks once, keeps the current state as a "Before restoring" version, then brings the version back.
Versions made under a different methodology, or with none recorded, are refused with the reason shown. A read-only project can compare but cannot restore.
Look at: crates/aegis-workbench/src/app/versions_tab.rs:652-667: the version is read and its methodology checked before anything is written (save, history, folder). This is the "nothing is lost" guarantee.
crates/aegis-workbench/src/app/versions_tab.rs:681-705: once the folder holds the restored version, the screen is replaced even if recording the "Restored" version fails. This was a deliberate change from "stop at the first failure", so the screen never differs from the folder.
crates/aegis-workbench/src/app/versions_tab.rs:647-651: restore with no history yet stops without creating one. Opening the store would otherwise write an empty history.
Risk: Restore overwrites the project folder. This was checked by a test that reopens the folder on its own and compares its bytes with the version. The test also checks that the "Before restoring" version still holds the unsaved edit, that a version from another methodology writes nothing (no history entry, folder still unsaved), and that Cancel on the confirm prompt restores nothing. The change-type chips in the comparison ("Added", "Removed", …) come untranslated from the existing comparison code. A Japanese user sees them in English (as the prompt specified).
View: git -C factory/worktrees/203-embedded-versions diff 967ee44bfdd8469795978eb6e94aa098d2272b1f..HEAD
## Findings
- crates/aegis-workbench/tests/versions_view.rs (restore_and_compare_refuse_other_methodology_content): the second `note(..).contains("methodology")` check after `compare` cannot fail on its own, because the note already says "methodology" from the restore just before it. `assert!(!compare(..))` still proves the refusal, so this is not blocking. A later slice could clear the note between the two checks.
## Lesson
[planner] A prompt that shows raw model strings (here `DiffLine.kind`) in the GUI should say whether they are translated; otherwise English leaks into the ja UI.
NEXT: human
