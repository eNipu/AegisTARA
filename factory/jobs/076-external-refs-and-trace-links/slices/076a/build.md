# Build 076-external-refs-and-trace-links / 076a

076a pending NEXT: planner


```
crates/aegis-client/src/commands.rs        |  20 +-
 crates/aegis-client/src/figures.rs         |   4 +-
 crates/aegis-client/src/inspector.rs       |   2 +
 crates/aegis-client/src/review.rs          |   4 +-
 crates/aegis-client/src/systems.rs         |   8 +-
 crates/aegis-client/src/undo_label.rs      |   4 +
 crates/aegis-client/src/view.rs            |   4 +
 crates/aegis-client/tests/external_refs.rs | 409 ++++++++++++++++++++++++++++-
 crates/aegis-model/src/description.rs      |   8 +-
 crates/aegis-model/src/error.rs            |   6 +
 crates/aegis-model/src/project.rs          |  19 +-
 crates/aegis-model/src/review.rs           |  10 +-
 crates/aegis-model/src/store/wire.rs       |   8 +
 13 files changed, 483 insertions(+), 23 deletions(-)
```


## Rework 1
- Fixed `unlinking_or_removing_a_step_keeps_tree_attachments_until_tree_removal` in `crates/aegis-client/tests/external_refs.rs` so the fixture asset carries property `3` (required by `AddThreat` with `category: 0` in `iso21434_r155`), resolving the `PropertyNotOnAsset` panic.

NEXT: reviewer

## Rework (1.2)

076a pending NEXT: reviewer
[20 tool calls]
