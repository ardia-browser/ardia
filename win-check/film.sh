#!/usr/bin/env bash
set -uo pipefail
L=$HOME/ardia-scratch/mega-swarm/sync-mobile/$1.log; shift
scripts/agent/run --ci --runner macos "$@" --artifact target/film-iphone --wait 5400 -- python3 -I win-check/film/film-iphone --on-runner --after "$(git rev-parse HEAD)" --before "$(git merge-base HEAD origin/main)" --steps "$(base64 -i win-check/film/steps.txt | tr -d '\n')" > "$L" 2>&1
echo "film exit $?"; grep -aE "actions/runs|artifact|apps:" "$L" | cut -c1-160
for s in before after; do echo "== $s"; grep -aE "FILM-|error:" "target/film-iphone/$s-steps.log" | tail -5 | cut -c1-400; done
