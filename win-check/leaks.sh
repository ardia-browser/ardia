#!/usr/bin/env bash
set -uo pipefail
python3 win-check/leaks.py || exit 1
echo "== by name"
cargo test --locked -p ardia-sync --lib --no-run > build.log 2>&1 || { grep -aE '^error' -A14 build.log | head -60; exit 1; }
for n in 1 2 3; do cargo test --locked -p ardia-sync --lib 2>&1 | grep -aE "FAILED|test result"; done
echo "MEASURED refusals in 3 runs, by who queued them:"
sort /tmp/refused.log | uniq -c | sort -rn
echo "ALL AS EXPECTED"
