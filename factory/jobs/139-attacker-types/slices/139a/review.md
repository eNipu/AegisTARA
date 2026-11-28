VERDICT: PASS
## For the owner
What changed: a methodology pack can now list "attacker types" (who carries out an attack step), with labels in more than one language, the same way it already lists attack types.
The built-in ISO/SAE 21434 pack now ships four: Insider, Vehicle owner, Remote hacker, Organised crime, each with a Japanese label.
Nothing uses them on attack steps yet (that is slice 139b). Packs without the list load and hash exactly as before.
Look at: crates/aegis-model/src/methodology/pack.rs:659 and :839 (the list is left out of the written pack when empty, which is what keeps old pack digests the same); crates/aegis-model/tests/attacker_types.rs:128 (pins the EU CRA digest taken before the change, so it proves old packs are unchanged); crates/aegis-model/tests/attacker_types.rs:95 (the builder's documented change to one test, see Risk).
Risk: low. The ISO pack's digest changes on purpose, and nothing in the repo pins it. Projects already saved against the old ISO pack digest will see that the pack changed, as happens with any pack update. One prompt item was met in a different way: the prompt asked for a test that refuses a translation of an undeclared attacker type key "with the same error as attack types", but attack types have no such check today (undeclared translation keys load for every list). The builder did not add a new check that would apply to every list. The test instead shows attacker types behave the same as attack types: both load an undeclared key, and both refuse a badly formed key with the same error. If you want undeclared translation keys refused, that needs its own slice covering all lists.
View: git -C factory/worktrees/139-attacker-types diff 81f47854ee3b561fb4b0ac5f53660cca6d45016c..HEAD
## Findings
none. Checked: limits are enforced at decode (BoundedVec / BoundedKeyMap capped at 32, the test covers 33 and exactly 32), duplicate keys, an unknown entry field, a pack without the list, fallback to the primary label for "de", the built-in pack resolving keys and Japanese labels written as literals, the canonical-bytes test through `expected()`, the digest sort and the translation key/label check. No new dependency, no panic path, all maps are BTreeMap.
## Lesson
[planner] Before writing a "Done when" test that copies an existing check ("same error as X"), confirm the check exists. Here no undeclared-translation-key check existed for attack types.
NEXT: human
