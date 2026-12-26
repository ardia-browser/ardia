#!/usr/bin/env bash
set -uo pipefail
D=$HOME/ardia-scratch/mega-swarm/sync-mobile
scripts/agent/run --ci --runner ubuntu --wait 3600 -- bash win-check/iphone-core.sh > "$D/back-iphone-core-2.log" 2>&1
echo "core exit $?"; grep -aE "clippy clean|test result|FAILED|panicked|^error|a_visit_that_moves|without one state|ALL AS|actions/runs" "$D/back-iphone-core-2.log" | cut -c1-200
scripts/agent/run --ci --runner macos --artifact target/film-iphone --wait 5400 -- python3 -I win-check/film/film-iphone --on-runner --after "$(git rev-parse HEAD)" --before "$(git merge-base HEAD origin/main)" --steps "$(base64 -i win-check/film/steps.txt | tr -d '\n')" > "$D/film-iphone-2.log" 2>&1
echo "film exit $?"; grep -aE "FILM|actions/runs|\"before\"|\"after\"|\"failed\"|artifact" "$D/film-iphone-2.log" | cut -c1-500
