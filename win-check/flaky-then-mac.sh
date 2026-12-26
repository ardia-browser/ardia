#!/usr/bin/env bash
set -uo pipefail
D=$HOME/ardia-scratch/mega-swarm/sync-mobile; WANT=$1
scripts/agent/run --ci --runner windows --wait 5400 -- bash win-check/two-flaky.sh > "$D/two-flaky.log" 2>&1
echo "#### windows, both tests: exit $?"; RUN=$(grep -o "actions/runs/[0-9]*" "$D/two-flaky.log" | head -1 | cut -d/ -f3); echo "run $RUN"
gh run view "$RUN" -R ardia-browser/ardia --log 2>/dev/null | cut -f3 | cut -c30- | sed -n '/== by name/,$p' | grep -aE "^this change|^main|UNEXPECTED|panicked|left:|right:|ALL AS|^error" | cut -c1-300
[ "$(git rev-parse HEAD)" = "$WANT" ] || { echo "OTHER COMMIT before mac"; exit 1; }
scripts/agent/run --ci --runner macos --wait 5400 -- bash win-check/oversized.sh > "$D/oversized-macos-6.log" 2>&1
echo "#### mac: exit $?"; grep -E "actions/runs|test result|UNEXPECTED|^ok, |ALL AS" "$D/oversized-macos-6.log" | cut -c1-260
