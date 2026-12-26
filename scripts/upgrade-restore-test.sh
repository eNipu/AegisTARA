#!/bin/sh
# Upgrade, backup and restore, as a customer would do them (job 245,
# docs/deployment.md "Back up and restore").
#
# Usage: scripts/upgrade-restore-test.sh [previous-ref]
#
#   previous-ref  the server release customers upgrade from: any git ref.
#                 Default: the newest v* tag before HEAD, else the pinned
#                 commit below (there was no release tag yet).
#
# 1. Builds the previous server in a git worktree and starts it on an empty
#    PostgreSQL 16 database (docker), with password login.
# 2. Writes data with it: two projects with ops, review notes and a baseline
#    (crates/aegis-server/examples/upgrade_probe.rs).
# 3. Starts this tree's server on the same database (it migrates the schema),
#    checks that every project, its history, review record, baseline and
#    VerifyAudit read the same, then writes more.
# 4. Backs the database up with pg_dump, restores it into an empty database
#    in a new container, starts the server on it without the first-admin
#    password (the accounts must come back too) and checks that nothing
#    changed; then writes once more.
#
# Prints one `ok` line per step and exits 1 on the first failure, leaving the
# server logs and dumps in the printed folder. Needs: cargo, git, docker.
# The previous build is kept under target/upgrade-restore/ between runs.
set -eu

# The last master commit before migration 009, so the upgrade has a schema
# change to apply. Replace it with the first release tag once one exists.
pinned=f998f19b978a4ab807f0c998e8ec1762636c2547

repo_root=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo_root"

case "${1:-}" in
    -h | --help) sed -n '2,27p' "$0"; exit 0 ;;
esac
previous=${1:-$(git describe --tags --abbrev=0 --match 'v*' HEAD^ 2>/dev/null || echo "$pinned")}
previous_commit=$(git rev-parse --verify --quiet "$previous^{commit}") \
    || { echo "error: $previous is not a commit" >&2; exit 2; }

state=$repo_root/target/upgrade-restore
work=$(mktemp -d "${TMPDIR:-/tmp}/upgrade-restore.XXXXXX")
password=$(od -An -N16 -tx1 /dev/urandom | tr -d ' \n')
port=$((20000 + $$ % 20000))
url=http://127.0.0.1:$port
pg_old=aegis-upgrade-$$-a
pg_new=aegis-upgrade-$$-b
server_pid=

cleanup() {
    status=$?
    [ -n "$server_pid" ] && kill "$server_pid" 2>/dev/null || true
    docker rm -f "$pg_old" "$pg_new" >/dev/null 2>&1 || true
    if [ "$status" -eq 0 ]; then
        rm -rf "$work"
    else
        echo "logs and dumps kept in $work" >&2
    fi
}
trap cleanup EXIT
trap 'exit 130' INT TERM

ok() { echo "ok    $1"; }
die() {
    echo "FAIL  $1" >&2
    shift
    for f in "$@"; do
        [ -f "$f" ] && sed 's/^/      /' "$f" | tail -n 30 >&2
    done
    exit 1
}

# --- Build both servers ------------------------------------------------------

echo "upgrade from $previous ($(git rev-parse --short "$previous_commit")) to $(git rev-parse --short HEAD)"
if [ -d "$state/previous" ]; then
    git -C "$state/previous" checkout -q --detach "$previous_commit"
else
    mkdir -p "$state"
    git worktree prune
    git worktree add -q --detach "$state/previous" "$previous_commit"
fi
(cd "$state/previous" && CARGO_TARGET_DIR=$state/target \
    cargo build --locked -q -p aegis-server --features dev-license --bin aegis-server) \
    >"$work/build-previous.log" 2>&1 || die "build the previous server" "$work/build-previous.log"
old_server=$state/target/debug/aegis-server
ok "built the previous server"

cargo build --locked -q -p aegis-server --features dev-license \
    --bin aegis-server --example upgrade_probe >"$work/build-current.log" 2>&1 \
    || die "build this server" "$work/build-current.log"
target_dir=${CARGO_TARGET_DIR:-$repo_root/target}
new_server=$target_dir/debug/aegis-server
probe=$target_dir/debug/examples/upgrade_probe
ok "built this server and the probe"

# --- Helpers -----------------------------------------------------------------

# postgres NAME: an empty PostgreSQL 16 database `aegis`, like deploy/compose.yaml.
postgres() {
    docker run -d --name "$1" -e POSTGRES_USER=aegis -e POSTGRES_PASSWORD=aegis \
        -e POSTGRES_DB=aegis -p 127.0.0.1::5432 postgres:16 >/dev/null
    # Over TCP: the image's first-start server listens on the socket only.
    tries=0
    until docker exec "$1" pg_isready -q -h 127.0.0.1 -U aegis -d aegis; do
        tries=$((tries + 1))
        [ "$tries" -lt 120 ] || return 1
        sleep 0.5
    done
}

db_url() {
    echo "postgresql://aegis:aegis@127.0.0.1:$(docker port "$1" 5432/tcp | head -n 1 | sed 's/.*://')/aegis"
}

# start BINARY CONTAINER LOG [ADMIN_PASSWORD]: a server with password login
# and no license check; no AEGIS_* variable leaks in from this shell.
start() {
    env -i PATH="$PATH" HOME="$HOME" RUST_LOG=info \
        AEGIS_LISTEN=127.0.0.1:$port AEGIS_DATABASE_URL="$(db_url "$2")" \
        AEGIS_AUTH=password AEGIS_DEV_LICENSE=1 AEGIS_ADMIN_PASSWORD="${4:-}" \
        "$1" >"$3" 2>&1 &
    server_pid=$!
    if ! "$probe" wait "$url" 2>>"$3"; then
        die "start $(basename "$3" .log)" "$3"
    fi
}

stop() {
    kill "$server_pid"
    wait "$server_pid" 2>/dev/null || true
    server_pid=
}

probe() {
    AEGIS_PROBE_PASSWORD=$password "$probe" "$@" "$url"
}

# same A B WHAT: the two dumps are identical.
same() {
    if ! diff -u "$1" "$2" >"$work/diff.txt"; then
        die "$3" "$work/diff.txt"
    fi
}

# --- Previous release --------------------------------------------------------

postgres "$pg_old" || die "start PostgreSQL 16"
start "$old_server" "$pg_old" "$work/previous.log" "$password"
probe seed >"$work/seed.txt" 2>&1 || die "write data with the previous server" "$work/seed.txt" "$work/previous.log"
probe dump >"$work/1-previous.txt" 2>&1 || die "read the data back from the previous server" "$work/1-previous.txt"
stop
ok "previous server wrote two projects, review notes and baselines"

# --- Upgrade -----------------------------------------------------------------

start "$new_server" "$pg_old" "$work/upgraded.log"
probe dump >"$work/2-upgraded.txt" 2>&1 || die "VerifyAudit after the upgrade" "$work/2-upgraded.txt" "$work/upgraded.log"
same "$work/1-previous.txt" "$work/2-upgraded.txt" "the upgrade kept every project, history, review note and baseline"
ok "upgrade kept every project, history, review note and baseline; VerifyAudit intact"
probe extend >"$work/extend.txt" 2>&1 || die "write after the upgrade" "$work/extend.txt" "$work/upgraded.log"
probe dump >"$work/3-extended.txt" 2>&1 || die "VerifyAudit after writing on the upgraded server" "$work/3-extended.txt"
stop
ok "upgraded server takes new ops and review notes"

# --- Backup and restore -------------------------------------------------------

docker exec "$pg_old" pg_dump -U aegis -d aegis --format=custom >"$work/aegis.dump" \
    || die "pg_dump"
postgres "$pg_new" || die "start an empty PostgreSQL 16"
docker exec -i "$pg_new" pg_restore -U aegis -d aegis --no-owner --exit-on-error \
    <"$work/aegis.dump" >"$work/restore.log" 2>&1 || die "pg_restore into an empty database" "$work/restore.log"
ok "pg_dump, then pg_restore into an empty database"

# No first-admin password: the server starts only if the accounts came back.
start "$new_server" "$pg_new" "$work/restored.log"
probe dump >"$work/4-restored.txt" 2>&1 || die "VerifyAudit after the restore" "$work/4-restored.txt" "$work/restored.log"
same "$work/3-extended.txt" "$work/4-restored.txt" "the restore kept every project, history, review note and baseline"
ok "restore kept the accounts, every project, history, review note and baseline; VerifyAudit intact"
probe extend >"$work/extend-restored.txt" 2>&1 || die "write after the restore" "$work/extend-restored.txt" "$work/restored.log"
probe dump >/dev/null 2>"$work/5-restored.txt" || die "VerifyAudit after writing on the restored server" "$work/5-restored.txt"
stop
ok "restored server takes new ops and review notes"
