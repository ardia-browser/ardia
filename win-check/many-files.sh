#!/usr/bin/env bash
set -uo pipefail
cp win-check/many_files.rs crates/ardia-sync/src/vault/many_files.rs
printf '\n#[cfg(test)]\nmod many_files;\n' >> crates/ardia-sync/src/vault/mod.rs
export CARGO_PROFILE_TEST_OPT_LEVEL=2 CARGO_PROFILE_DEV_OPT_LEVEL=2 CARGO_INCREMENTAL=0
echo "== by name"
cargo test --locked -p ardia-sync --lib many_files -- --nocapture --test-threads=1 > m.log 2>&1; code=$?
grep -aE "MEASURED|test result|panicked|^error" -A6 m.log | cut -c1-400 | head -80
[ $code = 0 ] && echo "ALL AS EXPECTED"; exit $code
