#!/usr/bin/env bash
set -uo pipefail
cargo test --locked -p ardia-app --lib -- plugins::v3 folder_watch > /tmp/t.txt 2>&1; echo "row: mac tests exit $?"; grep -E "^error|^warning: unus|^test result|FAILED$|panicked" -A9 /tmp/t.txt | head -50 | cut -c1-200 | sed 's/^/row:   /'
