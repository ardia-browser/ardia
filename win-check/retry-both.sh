#!/usr/bin/env bash
set -uo pipefail
D=$HOME/ardia-scratch/mega-swarm/sync-mobile; WANT=$1
scripts/agent/ci-status --run 51897562978 --wait --deadline 5400 > /dev/null 2>&1
one() {
  [ "$(git rev-parse HEAD)" = "$WANT" ] || { echo "OTHER COMMIT before $1"; exit 1; }
  local os=$1 L=$D/$2; shift 2
  scripts/agent/run --ci --runner "$os" --wait 5400 -- "$@" > "$L" 2>&1; local c=$?
  echo "#### $os exit $c $(grep -oE 'https://github.com/ardia-browser/ardia/actions/runs/[0-9]+' "$L" | head -1)"
  grep -aE '^== |ok, without|UNEXPECTED|ALL AS|^e: |FAILED|error:|→|Tests.swift:|Test run|<testsuite|BUILD|^exit|old copy' "$L" | cut -c1-280 | head -90
  return $c
}
one ubuntu retry-android-3.log env "ONLY=loading an unloaded tab" bash win-check/retry-android.sh; a=$?
one macos retry-iphone-3.log bash win-check/retry-iphone.sh; b=$?
exit $((a + b))
