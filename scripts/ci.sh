#!/bin/sh
# Run the CI quality gates (standards Q1, Q7) on every production crate:
# rustfmt, clippy, and the tests. The GitHub Actions `check` job runs this
# same script, so a green local run means a green `check` job.
#
# Usage: scripts/ci.sh [CRATE_DIR...]
#   With no arguments, checks the whole workspace (every crates/*/) in one
#   cargo run per step, so shared dependencies are built once. With crate
#   directories, checks each of them on its own, inside its directory.
#
# Steps:
#   test-list  every file in tests/ is in tests/all.rs (whole workspace only)
#   fmt     cargo fmt --check
#   clippy  cargo clippy --locked --all-targets -- -D warnings
#   test    cargo test --locked
# `--locked` fails if Cargo.lock is out of date, so CI builds exactly the
# committed dependency set.
#
# Keeps going after a failure, prints one `ok` or `FAIL` line per step, and
# prints the full output only for failing steps. Exits 1 if any step failed or
# if no crate was found. Inside GitHub Actions each crate is a folded log group
# and each failing step is an error annotation.
#
# Cost: three cargo runs for the workspace, or three per named crate.
set -eu

repo_root=$(cd "$(dirname "$0")/.." && pwd)

if ! command -v cargo >/dev/null 2>&1; then
    echo "error: cargo is not installed (https://rustup.rs)." >&2
    exit 127
fi

log=$(mktemp "${TMPDIR:-/tmp}/ci.XXXXXX")
trap 'rm -f "$log"' EXIT
# Stop on Ctrl-C or TERM instead of moving on to the next step.
trap 'rm -f "$log"; exit 130' INT TERM

in_actions=false
[ "${GITHUB_ACTIONS:-}" = "true" ] && in_actions=true

checked=0
failed=0
# Space-separated "crate/step" list for the summary line.
failures=""

# run_step CRATE DIR STEP COMMAND...
# Runs COMMAND inside DIR and records the result. O(1) besides the command.
run_step() {
    rs_crate=$1
    rs_dir=$2
    rs_step=$3
    shift 3
    if (cd "$rs_dir" && "$@") >"$log" 2>&1; then
        echo "ok    $rs_crate $rs_step"
    else
        echo "FAIL  $rs_crate $rs_step"
        sed 's/^/      /' "$log"
        if [ "$in_actions" = true ]; then
            echo "::error title=ci.sh::FAIL $rs_crate $rs_step"
        fi
        failed=$((failed + 1))
        failures="$failures $rs_crate/$rs_step"
    fi
}

# Prints each test file that tests/all.rs of its crate does not list, so that
# would never run.
unlisted_tests() {
    ut_found=0
    for ut_file in "$repo_root"/crates/*/tests/*.rs; do
        ut_all=$(dirname "$ut_file")/all.rs
        ut_name=$(basename "$ut_file")
        if [ -f "$ut_all" ] && [ "$ut_name" != all.rs ] &&
            ! grep -qF "#[path = \"$ut_name\"]" "$ut_all"; then
            echo "$ut_file is not listed in $ut_all"
            ut_found=1
        fi
    done
    return $ut_found
}

# check_crate DIR
# Runs every step for the crate in DIR, even after an earlier step failed.
check_crate() {
    cc_dir=$1
    cc_crate=$(basename "$cc_dir")
    if [ ! -f "$cc_dir/Cargo.toml" ]; then
        echo "error: no Cargo.toml in $cc_dir" >&2
        failed=$((failed + 1))
        failures="$failures $cc_crate/manifest"
        return 0
    fi
    checked=$((checked + 1))
    [ "$in_actions" = true ] && echo "::group::$cc_crate"
    run_step "$cc_crate" "$cc_dir" fmt cargo fmt --check
    run_step "$cc_crate" "$cc_dir" clippy cargo clippy --locked --all-targets -- -D warnings
    run_step "$cc_crate" "$cc_dir" test cargo test --locked
    [ "$in_actions" = true ] && echo "::endgroup::"
    return 0
}

if [ "$#" -gt 0 ]; then
    for dir in "$@"; do
        check_crate "${dir%/}"
    done
else
    # Per-crate runs rebuilt shared dependencies once per crate (each crate
    # unifies features on its own) and CI ran out of time. A failure still
    # names its crate in the output. MSRV in ci.yml checks each crate alone.
    for manifest in "$repo_root"/crates/*/Cargo.toml; do
        [ -f "$manifest" ] && checked=$((checked + 1))
    done
    if [ "$checked" -gt 0 ]; then
        [ "$in_actions" = true ] && echo "::group::workspace"
        run_step workspace "$repo_root" test-list unlisted_tests
        run_step workspace "$repo_root" fmt cargo fmt --all --check
        run_step workspace "$repo_root" clippy cargo clippy --locked --workspace --all-targets -- -D warnings
        run_step workspace "$repo_root" test cargo test --locked --workspace
        [ "$in_actions" = true ] && echo "::endgroup::"
    fi
fi

if [ "$checked" -eq 0 ]; then
    if [ "$#" -gt 0 ]; then
        echo "error: no crates found in: $*" >&2
    else
        echo "error: no crates found under $repo_root/crates" >&2
    fi
    exit 1
fi

if [ "$failed" -ne 0 ]; then
    echo "$failed step(s) failed in $checked crate(s):$failures"
    exit 1
fi
echo "all steps passed in $checked crate(s)"
