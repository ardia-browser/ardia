#!/usr/bin/env bash
set -u
cd engine/chromium/src/chrome/browser/ardia/tests || exit 1
echo "cores=$(nproc) $(clang++ --version | head -1)"
TIMEFORMAT=%R
measure() {
  local module=$1 load=$2 seconds status
  seconds=$( { time python3 -m unittest "$module" >/tmp/bench.log 2>&1; } 2>&1 )
  status=$(tail -1 /tmp/bench.log)
  printf 'BENCH %-8s %-30s wall=%6.1fs %s\n' "$load" "$module" "$seconds" "$status"
  case "$status" in OK*) ;; *) tail -30 /tmp/bench.log ;; esac
}
for load in idle loaded; do
  hogs=()
  if [ "$load" = loaded ]; then
    for _ in $(seq "$(nproc)"); do bash -c 'while :; do :; done' & hogs+=($!); done
  fi
  rounds=1
  [ "$load" = loaded ] && rounds=2
  for _ in $(seq "$rounds"); do
    for m in cli_fastpaths cli_track_c cli_media_lean cli_agentic_track_b; do
      measure "before_$m" "$load"
      measure "test_$m" "$load"
    done
  done
  [ "${#hogs[@]}" -eq 0 ] || kill "${hogs[@]}"
done
