#!/usr/bin/env bash
set -uo pipefail
bad=0; rustfmt --check --edition 2024 crates/ardia-app/src/folder_watch/backend.rs crates/ardia-app/src/folder_watch/notify_backend/tests.rs > /tmp/f.txt 2>&1 && echo "row: format ok" || { echo "row: FORMAT"; grep -E "^[+-]|Diff" /tmp/f.txt | head -20 | sed 's/^/row:   /'; bad=1; }
scripts/gpui-checks.sh --crates ardia-app lint clippy > /tmp/c.txt 2>&1 && echo "row: lint and clippy ok" || { echo "row: LINT/CLIPPY"; grep -E "^(error|warning)|-->|✖|fail" -A3 /tmp/c.txt | head -30 | cut -c1-200 | sed 's/^/row:   /'; bad=1; }
timeout 2400 cargo test --locked -p ardia-app --lib -- plugins::v3 folder_watch shared_folders user_scripts config_theme sync_engine config_settings native_messaging > /tmp/t.txt 2>&1; echo "row: tests exit $?"; grep -E "^error|^test result|FAILED$" -A5 /tmp/t.txt | head -30 | cut -c1-200 | sed 's/^/row:   /'
node scripts/gpui-invariants.test.mjs 2>&1 | grep -E "^ℹ (pass|fail)|exceeds" | sed 's/^/row:   /'; node apps/browser/src/conventions.test.mjs 2>&1 | grep -E "^ℹ (pass|fail)|^ +new " | grep -v probe-held | sed 's/^/row:   /'; exit $bad
