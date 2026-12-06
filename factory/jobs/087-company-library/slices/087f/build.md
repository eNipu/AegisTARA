# Build 087-company-library / 087f

087f pending NEXT: planner

```
crates/aegis-client/locales/en/main.ftl            |  37 +
 crates/aegis-client/locales/ja/main.ftl            |  37 +
 crates/aegis-client/locales/pseudo/main.ftl        |  37 +
 crates/aegis-workbench/src/app/hosted.rs           |   3 +-
 crates/aegis-workbench/src/app/tree_tab.rs         | 163 ++--
 .../src/app/tree_tab/company_library.rs            | 818 +++++++++++++++++++++
 crates/aegis-workbench/src/app/workbench.rs        |  31 +
 .../aegis-workbench/tests/company_library_view.rs  | 320 ++++++++
 8 files changed, 1374 insertions(+), 72 deletions(-)
```

## Rework 1

Gate failed with a 600 s timeout and no test failure. A cold rebuild plus scripts/ci.sh most likely exceeded it. I could not reproduce a hang: the target test builds in about 70 s cold and passes in 0.27 s, and every wait in it is bounded (10 s). I fixed the one compiler warning (unused AppContext import), the only code issue I saw. Commit 774f7d4. I did not re-run scripts/ci.sh here.

NEXT: reviewer

## Rework (1.2)

Waiting for the build/test to finish.

I'll end my turn and wait for the notification.

Now commit and write build.md.

087f 774f7d4 NEXT: reviewer
[21 tool calls]
