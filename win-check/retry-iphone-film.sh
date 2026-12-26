#!/usr/bin/env bash
set -uo pipefail
python3 -I win-check/film-retry/film-downloads.py 8fbfc05b3a0417ae883385f86eac9fe87b5951e5 4a591cd1783b1464d26709bb49de72d1d8201cce; film=$?
echo "film exit $film"
for s in before after; do grep -aE 'FILM-' "target/film-iphone/retry-$s-steps.log" | tail -4 | cut -c1-400; echo "== server $s"; cat "target/film-iphone/retry-$s-server.log"; done
xcrun simctl shutdown all
bash win-check/retry-iphone.sh; checks=$?
echo "checks exit $checks"; exit $film
