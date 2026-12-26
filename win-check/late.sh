#!/usr/bin/env bash
set -uo pipefail
run() { cargo test --locked -p ardia-sync --lib late_files -- --nocapture --test-threads=1 2>&1 | grep -a -E "FACT|^error|test result|panicked|\.\.\. "; }
echo "== with the rule"
run
echo "== with the rule off"
python3 - <<'P'
p = "crates/ardia-sync/src/lib.rs"
s = open(p).read()
a = "only_computer: summary::only_computer(&inner.scopes, device, now_ms()),"
assert s.count(a) == 1
open(p, "w").write(s.replace(a, "only_computer: summary::only_computer(&inner.scopes, device, now_ms()) && false,"))
P
run
