# Contributing

Thank you for looking. Small, focused changes are easiest to review. For anything
bigger than a fix, open an issue first, so that nobody builds the same thing twice
or builds something that does not fit.

## What helps most

- **A methodology pack** for your industry (medical, rail, industrial, energy).
  Packs are data, not code: see [`crates/aegis-model/packs/`](crates/aegis-model/packs).
- **Attack library content** from public knowledge. Never from a client's work.
- **Translations and corrections**: `crates/aegis-client/locales/`.
- **Import formats**: a scanner or a tester's report that the findings import
  does not read yet. Attach a small example without real data.
- **Bug reports** with the steps to repeat them.

## Set up

You need Rust 1.100.1 or newer. The desktop app builds on macOS and Windows; the
server and the libraries build on Linux too.

```sh
cargo run -p aegis-workbench                  # the desktop app
cargo test -p aegis-client                    # the tests of one crate
scripts/ci.sh                                 # everything CI runs
git config core.hooksPath .githooks           # check before every push
```

A local server with password sign-in:

```sh
AEGIS_AUTH=password AEGIS_ADMIN_PASSWORD='choose a long one' AEGIS_DEV_LICENSE=1 \
  cargo run -p aegis-server --features dev-license
```

RustRover reads ready-made run configurations from `.idea/runConfigurations/`.

## Where things are

| Crate | What is in it |
|---|---|
| [`aegis-model`](crates/aegis-model) | The project, the risk engine, the methodology packs, the operation log |
| [`aegis-client`](crates/aegis-client) | Everything the app knows without drawing it: commands, pages, reports, imports, sync, languages |
| [`aegis-workbench`](crates/aegis-workbench) | The desktop app (GPUI) |
| [`aegis-canvas`](crates/aegis-canvas) | Layout and drawing of attack trees and diagrams |
| [`aegis-server`](crates/aegis-server) | The server a customer runs: projects, leases, roles, audit log |
| [`aegis-proto`](crates/aegis-proto) | The protocol between app and server |
| [`aegis-auth`](crates/aegis-auth) | Sign-in, tokens, TLS |
| [`aegis-license`](crates/aegis-license) | License files and update manifests |

Start with [the architecture](docs/current-architecture.md). The
[decision records](docs/adr) say why things are the way they are, and
[the engineering standards](docs/engineering-standards.md) are binding.

## Rules for a change

- It has a test that fails without it.
- `scripts/ci.sh` passes: formatting, Clippy without warnings, all tests.
- Every text a user sees is in all three catalogs: English, Japanese and the
  pseudo language (`crates/aegis-client/locales/`). If you cannot write Japanese,
  say so in the pull request.
- Risk rules live in the model or in a pack, never in the window.
- A new dependency needs a license that [`deny.toml`](deny.toml) admits.
- Commit messages carry no signature of an AI agent or tool.

## Your contribution and the license

AegisTARA is free for noncommercial use and is sold to companies. Both need the
right to use what you send. By opening a pull request you confirm that

1. you wrote the change, or have the right to submit it, and
2. you keep your copyright, and you give the owner of this project a permanent,
   worldwide, royalty-free right to use, change and distribute your contribution
   as part of AegisTARA, under the license of this repository and under commercial
   licenses.

If your employer owns what you write, ask them first. If you do not agree, an
issue that describes the idea helps just as much.

## Conduct

Be kind and stay on the subject. Do not post real weaknesses of real products or
anything a client told you in confidence. Whoever makes others unwelcome will be
asked to stop, and blocked if they do not. Report problems to
tokhandaker@outlook.com.
