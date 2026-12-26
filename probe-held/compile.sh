#!/usr/bin/env bash
set -uo pipefail
rustfmt --edition 2024 --check $(git diff --name-only HEAD^ -- 'crates/*.rs' 2>/dev/null) > /tmp/f.txt 2>&1 && echo "row: format ok" || { echo "row: FORMAT"; grep -E "^[+-]|^Diff" /tmp/f.txt | head -40 | sed 's/^/row:   /'; }
timeout 2400 cargo test --locked -p ardia-app --lib -- plugins::v3 folder_watch shared_folders user_scripts config_theme sync_engine > /tmp/t.txt 2>&1; echo "row: tests exit $?"; grep -E "^error|^warning: unus|^test result|FAILED$|panicked" -A9 /tmp/t.txt | head -70 | cut -c1-200 | sed 's/^/row:   /'
bash probe-held/lint.sh; node scripts/gpui-invariants.test.mjs 2>&1 | grep -E "^ℹ (pass|fail)|exceeds" | sed 's/^/row:   /'
