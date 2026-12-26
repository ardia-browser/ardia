#!/usr/bin/env bash
set -uo pipefail
D=$HOME/ardia-scratch/mega-swarm/sync-mobile; WANT=$1
for os in ubuntu windows macos; do
  [ "$(git rev-parse HEAD)" = "$WANT" ] || { echo "OTHER COMMIT before $os"; exit 1; }
  L="$D/open-writes-$os-2.log"
  scripts/agent/run --ci --runner $os --wait 5400 -- bash win-check/open-writes.sh > "$L" 2>&1
  code=$?; RUN=$(grep -o "actions/runs/[0-9]*" "$L" | head -1 | cut -d/ -f3)
  echo "#### $os: run $RUN exit $code"
  gh run view "$RUN" -R ardia-browser/ardia --log 2>/dev/null | cut -f3 | cut -c30- | awk '/^== by name/{on=1} on; /ALL AS EXPECTED|Process completed/{exit}' | grep -aE "^== |^test .*(ok|FAILED)|panicked|test result|^error|^warning|UNEXPECTED|^ok, |^after|ALL AS|round [0-9]|left:|right:|^ +-->" | grep -avE "^test .* \.\.\. ok$" | cut -c1-420 | head -90
  [ $code = 0 ] || exit 1
done
