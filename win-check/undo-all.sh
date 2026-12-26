#!/usr/bin/env bash
set -uo pipefail
D=$HOME/ardia-scratch/mega-swarm/sync-mobile; WANT=$1
bash win-check/undo-linux.sh "$WANT" || exit 1
L="$D/undo-memory-2.log"
scripts/agent/run --ci --runner macos --wait 5400 -- bash win-check/undo-memory.sh > "$L" 2>&1; code=$?
R=$(grep -o "actions/runs/[0-9]*" "$L" | head -1 | cut -d/ -f3); echo "#### memory: run $R exit $code"
gh run view "$R" -R ardia-browser/ardia --log 2>/dev/null | cut -f3 | cut -c30- | awk '/^== by name/{on=1} on; /ALL AS EXPECTED|Process completed/{exit}' | cut -c1-260 | head -60
[ $code = 0 ] || exit 1
sed 's/for os in ubuntu/for os in windows macos/' win-check/undo-linux.sh > win-check/undo-rest.sh
bash win-check/undo-rest.sh "$WANT"
