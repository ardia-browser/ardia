#!/usr/bin/env bash
set -uo pipefail
bad=0; cargo fmt -p ardia-app -- --check > /tmp/f.txt 2>&1 && echo "row: format ok" || { echo "row: FORMAT"; head -40 /tmp/f.txt | sed 's/^/row:   /'; bad=1; }
CARGO_INCREMENTAL=1 cargo test --locked -p ardia-app --lib --no-fail-fast > /tmp/t.txt 2>&1; r=$?; echo "row: all ardia-app tests exit $r"; grep -E "^error|^warning: unus|^test result|FAILED$|panicked" -A6 /tmp/t.txt | head -60 | cut -c1-220 | sed 's/^/row:   /'; [ $r = 0 ] || bad=1
[ "$(uname)" = Darwin ] || bash probe-held/lint.sh; exit $bad
