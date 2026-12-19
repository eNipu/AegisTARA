#!/bin/sh
# Print the one product version: `version` in [workspace.package] of the root
# Cargo.toml (job 244). Every crate inherits it; a release tag is `v<version>`.
set -eu
repo_root=$(cd "$(dirname "$0")/.." && pwd)
version=$(sed -n '/^\[workspace\.package\]/,/^\[/s/^version = "\(.*\)"$/\1/p' "$repo_root/Cargo.toml")
[ -n "$version" ] || { echo "error: no version in [workspace.package] of Cargo.toml" >&2; exit 1; }
echo "$version"
