#!/usr/bin/env bash
# Builds once, then runs the test binaries four at a time. Usage: tools/test.sh [name-filter]
set -uo pipefail
export RUST_MIN_STACK=8388608 # as in .cargo/config.toml, which only cargo reads and these programs start without it
root=$(dirname "$(dirname "$(readlink -f "$0")")"); log=$(mktemp -d)
cargo test --manifest-path "$root/Cargo.toml" --no-run --message-format=json 2>"$log/build" |
  node -e 'require("readline").createInterface({input:process.stdin}).on("line",l=>{let m;try{m=JSON.parse(l)}catch{return}if(m.executable&&m.profile?.test)console.log(m.target.name+" "+m.manifest_path.replace(/\/Cargo.toml$/,"")+" "+m.executable)})' > "$log/bins" || { grep -A12 '^error' "$log/build"; exit 1; }
one() { cd "$2" && "$3" >"$4/$1.log" 2>&1; code=$?; echo "$([ $code = 0 ] && echo ok || echo FAILED) $1: $(grep '^test result' "$4/$1.log" | cut -d. -f2 | cut -d';' -f1,2)"; [ $code = 0 ] || { grep -A6 'panicked at' "$4/$1.log" | cut -c1-1200; return 1; }; }
export -f one
grep -qE "${1:-.}" "$log/bins" || { echo "No test binary matches '$1'. There are: $(cut -d" " -f1 "$log/bins" | paste -sd" ")"; exit 1; }
grep -E "${1:-.}" "$log/bins" | sed "s|$| $log|" | xargs -P 4 -L1 bash -c 'one "$@"' _
