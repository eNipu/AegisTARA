#!/bin/sh
# Run every line of docs/release-checklist.md that a machine can check, then
# print the lines only the owner can do (job 246).
#
# Usage: scripts/release-check.sh [--fast]
#   --fast  skips the long runs (scripts/ci.sh, the server image, the
#           upgrade and restore test, the offline-bundle test); use it while preparing, never for the
#           release itself.
#
# Prints one `ok`, `FAIL` or `skip` line per check and exits 1 if any check
# failed. A `skip` is not a pass: the release needs every line `ok`.
#
# Needs: cargo, cargo-deny, git; docker for the image and upgrade checks;
# AEGIS_TEST_DATABASE_URL for the PostgreSQL tests (scripts/ci.sh).
set -eu

repo_root=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo_root"

fast=false
case "${1:-}" in
    --fast) fast=true ;;
    "") ;;
    *) echo "usage: $0 [--fast]" >&2; exit 2 ;;
esac

log=$(mktemp "${TMPDIR:-/tmp}/release-check.XXXXXX")
trap 'rm -f "$log"' EXIT
trap 'rm -f "$log"; exit 130' INT TERM

failed=0

ok() { echo "ok    $1"; }
skip() { echo "skip  $1 ($2)"; }
fail() {
    echo "FAIL  $1"
    [ -n "${2:-}" ] && echo "      $2"
    failed=$((failed + 1))
}

# check NAME COMMAND...: ok when COMMAND exits 0; its output only on failure.
check() {
    c_name=$1
    shift
    if "$@" >"$log" 2>&1; then
        ok "$c_name"
    else
        fail "$c_name"
        sed 's/^/      /' "$log" | tail -n 40
    fi
}

# key_count FILE: the number of key lines (not blank, not `#`).
key_count() {
    grep -cv '^[[:space:]]*\(#\|$\)' "$1" || true
}

version=$(scripts/version.sh)
echo "AegisTARA $version release check"
echo

# --- Build -----------------------------------------------------------------

if [ -n "$(git status --porcelain)" ]; then
    fail "clean checkout" "git status shows uncommitted changes"
else
    ok "clean checkout"
fi
tag=$(git describe --exact-match --tags HEAD 2>/dev/null || true)
if [ "$tag" = "v$version" ]; then
    ok "HEAD is tagged v$version"
else
    fail "HEAD is tagged v$version" "found: ${tag:-no tag}"
fi

pinned=$(sed -n 's/^  RUST_TOOLCHAIN: "\(.*\)"$/\1/p' .github/workflows/ci.yml)
have=$(rustc --version | cut -d ' ' -f 2)
if [ -n "$pinned" ] && [ "$have" = "$pinned" ]; then
    ok "toolchain is the pinned $pinned (RUST_TOOLCHAIN in ci.yml, ADR 0007)"
else
    fail "toolchain is the pinned ${pinned:-?}" "rustc is $have"
fi

profile=$(sed -n '/^\[profile\.release\]/,/^\[/p' Cargo.toml)
if echo "$profile" | grep -q '^lto = "fat"' \
    && echo "$profile" | grep -q '^codegen-units = 1' \
    && echo "$profile" | grep -q '^strip = "symbols"'; then
    ok "release profile: fat LTO, one codegen unit, stripped"
else
    fail "release profile: fat LTO, one codegen unit, stripped"
fi

if [ "$fast" = true ]; then
    skip "scripts/ci.sh" "--fast"
elif [ -z "${AEGIS_TEST_DATABASE_URL:-}" ]; then
    fail "scripts/ci.sh with PostgreSQL" "AEGIS_TEST_DATABASE_URL is unset, so the PostgreSQL tests would be skipped"
else
    check "scripts/ci.sh with PostgreSQL" scripts/ci.sh
fi

# --- Licenses ----------------------------------------------------------------

check "scripts/deny.sh" scripts/deny.sh
check "tools/deny-fixtures/run.sh" tools/deny-fixtures/run.sh
if cargo tree --locked --workspace -e normal --prefix none 2>/dev/null | grep -qi '^slint'; then
    fail "no Slint crate in the build (D44)"
else
    ok "no Slint crate in the build (D44)"
fi

# --- License keys ------------------------------------------------------------

vendor=crates/aegis-license/keys/vendor.keys
update=crates/aegis-license/keys/update.keys
if [ "$(key_count "$vendor")" -gt 0 ]; then
    ok "$vendor holds a key"
else
    fail "$vendor holds a key" "empty: this build accepts no license"
fi
if [ "$(key_count "$update")" -gt 0 ]; then
    ok "$update holds a key"
else
    fail "$update holds a key" "empty: no update manifest can be verified"
fi
shared=$( (grep -v '^[[:space:]]*\(#\|$\)' "$vendor" | awk '{print $2}'; \
           grep -v '^[[:space:]]*\(#\|$\)' "$update" | awk '{print $2}') | sort | uniq -d)
if [ -z "$shared" ]; then
    ok "update keys differ from license keys"
else
    fail "update keys differ from license keys"
fi

if cargo tree --locked -p aegis-server -e features 2>/dev/null | grep -qE 'dev-license|dev-auth'; then
    fail "aegis-server builds without dev-license and dev-auth"
else
    ok "aegis-server builds without dev-license and dev-auth"
fi
if [ -n "${AEGIS_DEV_AUTH:-}${AEGIS_DEV_LICENSE:-}" ]; then
    fail "AEGIS_DEV_AUTH and AEGIS_DEV_LICENSE are unset here"
else
    ok "AEGIS_DEV_AUTH and AEGIS_DEV_LICENSE are unset here"
fi

# --- Server image and offline bundle ----------------------------------------

if [ "$fast" = true ]; then
    skip "deploy/verify-image.sh" "--fast"
elif ! command -v docker >/dev/null 2>&1; then
    fail "deploy/verify-image.sh" "docker is not installed"
else
    check "deploy/verify-image.sh (customer image, non-root, no dev features)" deploy/verify-image.sh
fi
if [ "$fast" = true ]; then
    skip "scripts/upgrade-restore-test.sh" "--fast"
elif ! command -v docker >/dev/null 2>&1; then
    fail "scripts/upgrade-restore-test.sh" "docker is not installed"
else
    check "scripts/upgrade-restore-test.sh (upgrade from the previous tag, VerifyAudit, backup and restore)" \
        scripts/upgrade-restore-test.sh
fi
if [ "$fast" = true ]; then
    skip "scripts/offline-bundle-test.sh" "--fast"
else
    check "scripts/offline-bundle-test.sh" scripts/offline-bundle-test.sh
fi

# --- Product security pack ---------------------------------------------------

check "scripts/check-security-pack.sh --complete" scripts/check-security-pack.sh --complete

# --- What only the owner can check -------------------------------------------

cat <<EOF

For the owner (docs/release-checklist.md; tick each in the release notes):
  - The license and update private keys are offline, in no repository or CI
    secret that builds pull requests; the update key is held by fewer people.
  - \`aegis-license inspect\` reads a license made with the production key.
  - The update address is decided and given to customers (empty if air gapped).
  - The customer's login method is agreed (OIDC, or password for a trial).
  - \`cargo bench -p aegis-canvas\` shows no budget regression.
  - The draft release from the Release workflow has every file and SHA256SUMS;
    update.aegis is signed and a client on the previous release is offered it.
  - The offline bundle and its update public key PEM reach offline customers.
  - Release notes: security support end date, fixed vulnerabilities with
    severity and credit, ENGINE_VERSION and the oplog format version.
  - Private vulnerability reporting is on for the repository.
  - Every security pack chapter was re-read for this release, English and
    Japanese, and built \`Planned\` rows are updated.
EOF

echo
if [ "$failed" -ne 0 ]; then
    echo "$failed check(s) failed"
    exit 1
fi
echo "every machine check passed"
