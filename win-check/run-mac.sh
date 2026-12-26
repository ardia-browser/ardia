#!/usr/bin/env bash
set -uo pipefail
export GPUI_CHECKS_HERE=1
bad=0
logs=$(mktemp -d)
. scripts/lib/runtime-shaders.sh
shader_flags=()
set_shader_flags ardia-app
echo "shader flags: ${shader_flags[*]-}"
fail() { echo "UNEXPECTED: $*"; bad=1; }
errors() { grep -E "^(warning|error)" -A12 "$1" | cut -c1-240 | head -160; }

echo "== 1. clippy on the Mac"
scripts/gpui-checks.sh --crates ardia-sync-merge,ardia-sync,ardia-app clippy > "$logs/clippy" 2>&1 || { errors "$logs/clippy"; fail "clippy"; }

echo "== 2. build on the Mac"
{ cargo test --locked -p ardia-sync-merge -p ardia-sync --no-run && cargo test --locked -p ardia-app ${shader_flags[@]+"${shader_flags[@]}"} --lib --no-run; } > "$logs/build" 2>&1 || { errors "$logs/build"; echo "UNEXPECTED: it doesn't build"; exit 1; }

run() {
  local name=$1 least=$2 passed; shift 2
  cargo test --locked --no-fail-fast "$@" > "$logs/$name" 2>&1 || fail "$name"
  grep -E "^test .*FAILED|panicked at" -A7 "$logs/$name" | cut -c1-300 | head -60
  passed=$(grep -cE "^test .*\.\.\. ok" "$logs/$name")
  echo "$name: $passed passed, $(grep -cE '^test .*\.\.\. FAILED' "$logs/$name") failed"
  [ "$passed" -ge "$least" ] || fail "$name: expected at least $least"
}
echo "== 3. tests"
run merge 50 -p ardia-sync-merge
run sync 150 -p ardia-sync
run plugins 100 -p ardia-app ${shader_flags[@]+"${shader_flags[@]}"} --lib -- plugins::v3 state_files
grep -E "running_time|prune_interleavings|growth" "$logs/merge" "$logs/sync" | cut -c1-200 | head -30
grep -E "^test .*(grants|storage).*\.\.\. " "$logs/plugins" | cut -c1-200
[ "$bad" = 0 ] && echo "ALL AS EXPECTED"
exit "$bad"
