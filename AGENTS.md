Follow `CLAUDE.md`.

**No AI agent or tool may sign a commit message.** No co-author, sign-off, "assisted by" or
"generated with" line, and no agent as author or committer. This rule is permanent: only the
owner may change it.

<!-- taktfab:no-commit-signature -->
## Commit Policy (Enforced)
- Every commit MUST be unsigned: use `git -c commit.gpgsign=false commit --no-gpg-sign`.
- NEVER include `Co-Authored-By:`, `Signed-off-by:`, `Generated-by:`, `Assisted-by:`, or any AI/model/tool attribution lines in commit messages.
