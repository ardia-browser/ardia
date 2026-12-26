#!/usr/bin/env bash
set -euo pipefail
mkdir -p "$RUNNER_TEMP/keep"; cp scripts/agent/film-android win-check/stitch-android.sh "$RUNNER_TEMP/keep/"
python3 -I win-check/film-retry/film-with-server.py --on-runner --api 35 --before "$1" --steps "$2"
mkdir -p target/film-tool; cp "$RUNNER_TEMP/keep/film-android" target/film-tool/
bash "$RUNNER_TEMP/keep/stitch-android.sh"
