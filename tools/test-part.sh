#!/usr/bin/env bash
# One part of the engine's tests, for running them on several machines at once. Together the parts are what `cargo test` runs.
# Usage: tools/test-part.sh <part, from 0> <how many parts>. LIST=1 only says what would run.
set -euo pipefail
cd "$(dirname "$(dirname "$(readlink -f "$0")")")"
part=$1 of=$2 names=()
while read -r f; do names+=(--test "$(basename "$f" .rs)"); done < <(find crates/server/tests -maxdepth 1 -name '*.rs' | LC_ALL=C sort | awk -v p="$part" -v n="$of" 'NR % n == p')
[ "${#names[@]}" -gt 0 ]
if [ "${LIST:-0}" = 1 ]; then printf '%s\n' "${names[@]}" | grep -v -- --test; exit; fi
if [ "$part" = 0 ]; then cargo test --locked --no-fail-fast --workspace --exclude keystead-server; cargo test --locked --no-fail-fast -p keystead-server --lib --bins; cargo test --locked -p keystead-server --doc; fi
cargo test --locked --no-fail-fast -p keystead-server "${names[@]}"
