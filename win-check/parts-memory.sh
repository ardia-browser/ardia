#!/usr/bin/env bash
set -euo pipefail
P=crates/ardia-sync/src/vault/mod.rs
export CARGO_PROFILE_TEST_OPT_LEVEL=2 CARGO_PROFILE_DEV_OPT_LEVEL=2 CARGO_INCREMENTAL=0
BACKLOG=$(mktemp -d); export BACKLOG
measure() {
  cp win-check/many_parts.rs crates/ardia-sync/src/vault/many_parts.rs
  printf '\n#[cfg(test)]\nmod many_parts;\n' >> $P
  cargo test --locked -p ardia-sync --lib --no-run > build.log 2>&1 || { grep -aE "^error" -A12 build.log | head -60; exit 1; }
  [ -n "$(ls -A "$BACKLOG")" ] || cargo test --locked -p ardia-sync --lib write_the_backlog > /dev/null 2>&1
  for n in 1 2 3; do cargo test --locked -p ardia-sync --lib measure_the_backlog -- --nocapture 2>&1 | grep -aoE "MEASURED.*|panicked.*" | sed "s/^/$1, run $n: /"; done
}
echo "== by name"
measure "with this change"
rm -rf "${PWD:?}/crates/ardia-sync" "${PWD:?}/crates/ardia-sync-merge"; tar -xzf win-check/before-parts.tgz
measure "before"
echo "ALL AS EXPECTED"
