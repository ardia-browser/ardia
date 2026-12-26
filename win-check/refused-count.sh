#!/usr/bin/env bash
set -uo pipefail
T=a_setting_whose_own_step_is_refused_is_never_shown_as_applied
measure() {
  local name=$1 bin failed=0 other=0 alone=0
  cargo test --locked -p ardia-sync --lib --no-run > build.log 2>&1 || { grep -aE '^error' -A12 build.log | head -40; exit 1; }
  bin=$(grep -aoE '\(.*ardia_sync-[0-9a-f]+\)' build.log | tail -1 | tr -d '()')
  [ -x "$bin" ] || { echo "UNEXPECTED: no test binary"; tail -5 build.log; exit 1; }
  for n in $(seq 1 12); do
    (cd crates/ardia-sync && "$bin") > run.log 2>&1 || {
      grep -aqE "^test .*$T.*FAILED" run.log && { failed=$((failed + 1)); grep -aA3 "$T' .*panicked" run.log | head -4; }
      grep -aE "^test .*FAILED$" run.log | grep -v "$T" && other=$((other + 1))
    }
  done
  for n in $(seq 1 40); do (cd crates/ardia-sync && "$bin" "$T") > one.log 2>&1 || alone=$((alone + 1)); done
  echo "MEASURED $name: $T failed in $failed of 12 whole runs, alone in $alone of 40; runs with other failures: $other"
}
echo "== by name"
measure "with #16897"
rm -rf "${PWD:?}/crates/ardia-sync" "${PWD:?}/crates/ardia-sync-merge"
tar -xzf win-check/before-parts.tgz
measure "before #16897"
echo "ALL AS EXPECTED"
