#!/usr/bin/env bash
set -uo pipefail
D=$HOME/ardia-scratch/mega-swarm/sync-mobile
one() {
  local os=$1 tree=$2 script=$3 L="$D/$4.log"
  scripts/agent/run --ci --runner "$os" --wait 5400 -- bash win-check/with-tree.sh "$tree" "win-check/$script" > "$L" 2>&1
  local code=$? RUN; RUN=$(grep -o "actions/runs/[0-9]*" "$L" | head -1 | cut -d/ -f3)
  echo "#### $4: run $RUN exit $code"
  gh run view "$RUN" -R ardia-browser/ardia --log 2>/dev/null | cut -f3 | cut -c30- | awk '/^== by name/{on=1} on; /ALL AS EXPECTED|Process completed/{exit}' | grep -aE "^== |MEASURED|FAILED|panicked|test result|^error|UNEXPECTED|^ok, |ALL AS" | cut -c1-330
}
one macos badfiles many-files.sh many-files-mac-after
for os in ubuntu windows macos; do one $os pr16810 open-writes.sh "open-writes-$os-3"; done
