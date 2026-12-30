#!/usr/bin/env bash
prep="$RUNNER_TEMP/prep"

wait_bg() {
  local name="$1" deadline=$((SECONDS + 900))
  until [ -f "$prep/$name.rc" ] || (( SECONDS > deadline )); do sleep 0.2; done
  [ -f "$prep/$name.rc" ] || { echo "::error::$name timed out"; exit 1; }
  [ ! -f "$prep/$name.log" ] || cat "$prep/$name.log" >&2
  [ "$(cat "$prep/$name.rc")" = 0 ] || { echo "::error::$name failed"; exit 1; }
}
