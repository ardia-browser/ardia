#!/usr/bin/env bash
set -uo pipefail
D=$HOME/ardia-scratch/mega-swarm/sync-mobile; WANT=$1
for os in ubuntu windows macos; do
  [ "$(git rev-parse HEAD)" = "$WANT" ] || { echo "OTHER COMMIT before $os"; exit 1; }
  L="$D/oversized-$os-7.log"; what="bash win-check/oversized.sh"
  [ $os = ubuntu ] && what="bash win-check/oversized.sh && scripts/gpui-checks.sh --crates ardia-sync fmt lint clippy test && echo GPUI CHECKS PASS"
  scripts/agent/run --ci --runner $os --wait 5400 -- bash -c "$what" > "$L" 2>&1
  code=$?; RUN=$(grep -o "actions/runs/[0-9]*" "$L" | head -1 | cut -d/ -f3)
  echo "#### $os: run $RUN exit $code"
  gh run view "$RUN" -R ardia-browser/ardia --log 2>/dev/null | cut -f3 | cut -c30- | sed -n '/== by name/,$p' | grep -aE "^== |^==> |FAILED|test result|^error|^warning|UNEXPECTED|^ok, |ALL AS|GPUI CHECKS|panicked|^ +-->" | cut -c1-260 | tail -45
  [ $code = 0 ] || exit 1
done
