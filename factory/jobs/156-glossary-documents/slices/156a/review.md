VERDICT: PASS
## For the owner
What changed: Glossary and document rows are now editable through new client edits (add row, set field, remove row) backed by stable ElementIds, with a shared projection that keeps the existing export API unchanged. Removal clears every stored attribute in the same edit so one undo restores the row exactly, and the model still refuses removal when a description attachment exists.
Look at: crates/aegis-client/src/commands.rs:2917 (RemoveProjectListRow emits attribute clears then RemoveElement) — confirm the clear-all-attributes-plus-remove shape is what the UI wants; crates/aegis-client/src/commands.rs:1879 (clear_descriptions_before_removal now skips Term/Document) — confirm no other path removes terms/documents (only RemoveProjectListRow does); crates/aegis-client/tests/glossary_documents.rs:606 (undo restores the exact canonical snapshot digest, redo re-removes, refusal leaves digest/history untouched).
Risk: none. Tests assert literal projected values, both lists, all fields, no-ops, every refusal class (Missing, UnknownChoice, EmptyName, model length/character errors), digest-exact undo/redo including legacy extra attributes, and all three persistence paths (snapshot, split files, OpCodec replay); they cannot pass without the feature.
View: git -C factory/worktrees/156-glossary-documents diff 675e1cbefc5caf207d8b4f350876a3adf101f6e7..HEAD
## Findings
- none
## Lesson
none
NEXT: human
