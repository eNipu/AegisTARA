VERDICT: PASS

# egm-implementation-readiness: 210-system-folders

Read `spec.md`, `plan.json`, `prompts/210a.md` and `prompts/210b.md` only. I checked that each prompt is unambiguous and self-contained, that its tests are falsifiable, and that its `max_lines` cap is realistic.

## Per slice

### 210a (hard, high risk, cap 320)
- Self-contained: yes. It reads files with line ranges, gives numbered steps per file, has an exact allow list that matches `plan.json`, and has a stop-and-report case for load paths outside `check_link_element`.
- Falsifiable tests: yes. There are five model tests and three client tests. Each one names its fixture, its operation and the exact `ModelError` variant (L09). The `system_use` test writes out every expected set and includes the derived plus explicit union case. The byte-equality checks cover "projects without links keep their bytes".
- Cap: the non-test code is about 110-140 lines (enum arms, wire/view arms, one loop, two edits and their `unchanged` arms, one unlink loop). That leaves plenty of room under 320, and Done-when 7 measures without tests.

### 210b (standard, normal risk, cap 300)
- Self-contained: yes. It restates what 210a delivered, gives exact locale strings for en and ja, the exact command-table row, and both the 39 → 40 count change and where it lives.
- Falsifiable tests: yes. Three client tests (the explorer folder lists are written out by hand) and one headless workbench test, which checks the icon before and after undo and checks that no bytes change when nothing is selected.
- Cap: the non-test code plus locales is about 120-150 lines. That is comfortably under 300, even though the gate counts the 9 locale lines.

## Non-blocking notes (builder can resolve; planner may tighten)

1. 210b, AC6 lists Goals and Claims, but no test covers them. Step 1 changes `add_row_edit` for all four tables, while `new_in_a_system_folder_creates_and_links_in_one_undo_step` only exercises `Damage` and `Controls`. Suggest asserting a two-edit `Edit::Batch` for `TableId::Goals` and `TableId::Claims` too (no explorer check, since no grid opens there).
2. 210b explorer hiding: the rule hides a folder only when `count == Some(0)`. The test expects `GoalsAndClaims`, `Risks`, `SharedSteps` and `Trees` to be absent for E. If any of those folders carries `count: None` today, the test fails as written. The builder should check the count each folder carries. If one is `None`, use the stop-and-report path rather than widening the rule silently.
3. 210b `grid_edit.rs`: if an existing test asserts that `add_row_edit` with `Owner::System` returns a bare `AddDamage` or `AddControl`, it will now see a `Batch`. The file is on the allow list. Updating that assertion to the new shape is intended, even though Done-when 6 says "still pass".
4. 210a "second `to_ops` is empty": the prompt adds the rule to `Edit::unchanged` but asserts on `to_ops`. The builder should confirm that `to_ops` short-circuits on `unchanged` (the codebase report places `unchanged` next to the `to_ops` wrapper). If the test runs via the workspace instead, assert that no op is sent.
5. 210a `system_use` test: the names `damage(D1)` / `set_of([A])` are descriptive. The real accessors are index-based (`u.damages[idx]`, `u.goal(idx)`). Adapt them, keeping every expected set written by hand.
6. 210a, other `LinkTarget` / `TargetKind` matches inside `aegis-model` (for example lint or workspace code) would sit outside the allow list. The stop-and-report clause covers this case. The codebase report found none.
7. 210b workbench test: AC9 says the no-selection case "shows a note", but the test only checks bytes. Optionally assert the note text `workbench-system-kind-pick`. A local `row(key)` helper is needed (codebase report note 2).

## Blocking defects

None.
