#!/usr/bin/env bash
set -euo pipefail
P=crates/ardia-sync/src/vault/mod.rs
export CARGO_PROFILE_TEST_OPT_LEVEL=2 CARGO_PROFILE_DEV_OPT_LEVEL=2 CARGO_INCREMENTAL=0
FEW=$(mktemp -d); MANY=$(mktemp -d)
measure() {
  cp win-check/many_undo.rs crates/ardia-sync/src/vault/many_undo.rs
  printf '\n#[cfg(test)]\nmod many_undo;\n' >> $P
  cargo test --locked -p ardia-sync --lib --no-run > build.log 2>&1 || { grep -aE "^error" -A12 build.log | head -60; exit 1; }
  if [ -z "$(ls -A "$FEW")" ]; then
    BACKLOG=$FEW KEYS=100 cargo test --locked -p ardia-sync --lib write_the_backlog > /dev/null 2>&1
    BACKLOG=$MANY KEYS=2000 cargo test --locked -p ardia-sync --lib write_the_backlog > /dev/null 2>&1
  fi
  for n in 1 2 3; do
    BACKLOG=$FEW KEYS=100 cargo test --locked -p ardia-sync --lib measure_the_backlog -- --nocapture 2>&1 | grep -aoE "MEASURED.*|panicked.*" | sed "s/^/$1, run $n: /"
    BACKLOG=$MANY KEYS=2000 cargo test --locked -p ardia-sync --lib measure_replacing_everything -- --nocapture 2>&1 | grep -aoE "MEASURED.*|panicked.*" | sed "s/^/$1, run $n: /"
  done
}
other() { rm -rf "${PWD:?}/crates/ardia-sync" "${PWD:?}/crates/ardia-sync-merge"; tar -xzf "win-check/$1.tgz"; }
echo "== by name"
measure "with the undo list"
other parts-16897; measure "#16897"
other before-parts; measure "before #16897"
echo "ALL AS EXPECTED"
