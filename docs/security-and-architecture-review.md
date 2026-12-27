# Security review

- Last review: 2026-12-27, files that come from outside (SEC-20 to SEC-22)
- Before that: 2026-12-26, the whole product before release 1.0 (SEC-13 to
  SEC-19), and 2026-10-26 (SEC-01 to SEC-12)
- Result: no open finding that blocks the release. No secret was found in the
  repository or in its history.

To report a weakness, see [SECURITY.md](../SECURITY.md).

## What was looked at

| Area | How | Result |
|---|---|---|
| Secrets in the code and in all of the git history | `gitleaks` over every branch, and a search for host names, account IDs, e-mail addresses and personal paths | No key, token or password. The hits are test fixtures and an example value |
| Known weaknesses in dependencies | `osv-scanner` and `cargo deny` on every lock file | Two packages updated (SEC-19). What remains are notices that a package is no longer maintained; `deny.toml` gives the reason for each |
| Server: every call, login, roles, tokens, connectors, language model gateway, plugin access | Read by hand | SEC-13 to SEC-16 |
| Build and release workflows | `actionlint` and read by hand | SEC-17 |
| Files the app and server write | Read by hand | SEC-18 |
| Files the app reads: Word, PDF, Excel, CSV, SARIF, JSON, ReqIF, Markdown, pictures, project folders | About a million damaged files, plus pictures made to use up time or memory (`crates/aegis-client/tests/damaged_files.rs`, `report_pictures.rs`; a short run is part of every build; the tests refuse any request for more than 1 GiB of memory, on every system) | SEC-20 |

Checked and found in order: SQL uses parameters only; exported tables cannot
start a formula; text is escaped in HTML and SVG; links open only `http` and
`https`; imports have size limits; updates are checked against a signature
before they are used; no `unsafe` code; logs hold no password or token; every
build action is pinned to one exact version.

## Findings of 2026-12-27

| ID | Severity | What was wrong | Fix |
|---|---|---|---|
| SEC-20 | Medium | An SVG figure with a colour such as `#é1234` closed the app when somebody exported a PDF, and a PNG that claims a huge size closed it on Linux, where the system refuses such a request for memory (macOS grants it, so the first round of tests did not see it). A figure can come from anybody who may edit the project | Pictures are checked before they are drawn: size (from the header, before anything is decoded), number of elements with every copy written out, layers. SVG is drawn by the `resvg` library without files, addresses or pictures inside the picture. A picture that cannot be drawn leaves a line of text and never stops the export |
| SEC-21 | Medium | The app told the server how confidential a project is before it asked the language model. A changed app could have sent a restricted project to a model outside the company | The server keeps that setting; only an administrator can change it, and every project starts as restricted |
| SEC-22 | Low | A Markdown file with very many opening brackets in a row kept an import busy: a second for 28 KB, and four times as long for twice the length. The window stayed usable, but one processor core did not | The step that took the time prepared the text for a use the app does not have; it is gone. Test: `many_open_brackets_do_not_stall_an_import` |

## Findings of 2026-12-26

| ID | Severity | What was wrong | Fix |
|---|---|---|---|
| SEC-13 | High | A service token was meant to be limited to chosen scopes and projects, but the server only checked the role of its account. A read-only token could write if its account had a role that can write. The app has no screen for these tokens, so only somebody who called the API directly could have one | `Access::allows` checks the token first. A token cannot create projects, manage members or change the state of library entries. Test: `a_token_can_do_no_more_than_its_scopes_and_projects` |
| SEC-14 | Medium | Behind a TLS proxy all users look like one address. Twenty wrong passwords from a stranger could block password login for everybody for up to 15 minutes | `AEGIS_BEHIND_PROXY=1` uses the address that the proxy reports; the compose file sets it. Test: `behind_a_proxy_one_address_cannot_lock_the_others_out` |
| SEC-15 | Low | The last owner of a project could not be removed, but could be given a smaller role | Refused. Test: `the_last_owner_keeps_the_role` |
| SEC-16 | Low | Changes to the language model settings were not in the event log | New events `ai_provider_set` and `ai_policy_set` |
| SEC-17 | Low | In the release workflow, the build scripts of dependencies ran in a step that could read the update key and a token that can write to the repository | The signing tool is built in its own step without secrets |
| SEC-18 | Low | Three copies of the code that writes secret files could drift apart | One function, `private_file::write`, with a test for the file mode |
| SEC-19 | Low | `rustix` and `heapless` had published weaknesses | Updated to 1.1.6 and 0.9.4 |

## Findings of 2026-10-26

All are fixed. The full text is in the git history
(`git show f41b23e:docs/security-and-architecture-review.md`).

| ID | Severity | Title | Status |
|---|---|---|---|
| SEC-01 | High | Many failed logins could reset all lock-outs | Fixed (060) |
| SEC-02 | High | Any signed-in user could change every project | Fixed (058): roles per project |
| SEC-03 | Medium | The replay check for login proofs could fill up | Fixed (060) |
| SEC-04 | Medium | Unknown callers could use up the password checks | Fixed (060), and SEC-14 for servers behind a proxy |
| SEC-05 | Medium | An encrypted database connection accepted any certificate | Fixed (061): `encrypt` and `verify` both check the certificate and the host name |
| SEC-06 | Medium | The event log could be changed without a trace | Fixed (062): hash chain |
| SEC-07 | Medium | Account changes were not one database step | Fixed (061) |
| SEC-08 | Low | Keys and passwords stayed in memory after use | Fixed (063) |
| SEC-09 | Low | Settings and exports were written with open file rights | Fixed (063) |
| SEC-10 | Low | No limits on connections and requests | Fixed (063) |
| SEC-11 | Info | Unmaintained packages of the former toolkit | Gone with the toolkit (D44) |
| SEC-12 | Info | One server per database | By design, see [deployment.md](deployment.md) |

## Known limits

- The server decides how confidential a project is for the language model. A
  project is `restricted` until an administrator says otherwise, and there is
  no screen for that yet (backlog 272).
- A user name can be blocked for up to 15 minutes by somebody who types wrong
  passwords for it. That is the price of slowing down guesses. Company login
  does not have it.
- `AEGIS_DB_TLS` is `off` unless it is set. The compose file keeps the database
  on a network that only the server reaches; set `verify` for any other place.
- The installers of 1.0 are not signed by Apple or Microsoft yet, so the
  operating system warns. The published SHA-256 sums let you check the files.
