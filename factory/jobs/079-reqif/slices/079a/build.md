# Build 079-reqif / 079a

079a none NEXT: planner

```
crates/aegis-client/locales/en/main.ftl            |   12 +
 crates/aegis-client/locales/ja/main.ftl            |   12 +
 crates/aegis-client/locales/pseudo/main.ftl        |   12 +
 crates/aegis-client/src/command_table.rs           |    4 +-
 crates/aegis-client/tests/command_table.rs         |    2 +-
 crates/aegis-client/tests/fixtures/reqif/README.md |   41 +
 .../aegis-client/tests/fixtures/reqif/tool-a.reqif |  196 +
 .../aegis-client/tests/fixtures/reqif/tool-b.reqif | 3857 ++++++++++++++++++++
 crates/aegis-client/tests/palette.rs               |   13 +
 crates/aegis-client/tests/reqif.rs                 |  143 +-
 crates/aegis-workbench/src/app/commands.rs         |   11 +-
 crates/aegis-workbench/src/app/mod.rs              |    1 +
 crates/aegis-workbench/src/app/reqif_exchange.rs   |  518 +++
 crates/aegis-workbench/src/app/workbench.rs        |    2 +
 crates/aegis-workbench/tests/command_wiring.rs     |    8 +
 15 files changed, 4828 insertions(+), 4 deletions(-)
```

## Rework (1.2)

079a pending NEXT: planner
