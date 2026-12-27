#!/usr/bin/env bash
# Runs every crate's tests from its packaged .crate file, outside the
# repository, as someone who downloads it from crates.io would: a test that
# reads a file the package leaves out fails here.
#
#     scripts/test-packages.sh
#
# The crates are unpacked into a temporary workspace that points each one at
# the others' packages instead of crates.io, so it works before they are
# published.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

version="$(cargo metadata --format-version 1 --no-deps --manifest-path "$root/Cargo.toml" |
    python3 -I -c 'import json, sys; print(json.load(sys.stdin)["packages"][0]["version"])')"

rm -f "$root"/target/package/*-"$version".crate
cargo package --workspace --allow-dirty --no-verify --quiet --manifest-path "$root/Cargo.toml"

members=()
patches=()
for crate in "$root"/target/package/*-"$version".crate; do
    tar xzf "$crate" -C "$work"
    dir="$(basename "$crate" .crate)"
    members+=("\"$dir\"")
    patches+=("${dir%-"$version"} = { path = \"$dir\" }")
done
# tar keeps the files' times; newer ones make cargo rebuild rather than
# trust an older build.
find "$work" -type f -exec touch {} +

{
    echo "[workspace]"
    echo "members = [$(IFS=,; echo "${members[*]}")]"
    echo 'resolver = "3"'
    echo
    echo "[patch.crates-io]"
    printf '%s\n' "${patches[@]}"
} > "$work/Cargo.toml"

cd "$work"
CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_TARGET_DIR="$root/target/package-tests" \
    cargo test --quiet --workspace --no-fail-fast
echo "All packaged crates' tests pass."
