#!/usr/bin/env bash
set -uo pipefail
bad=0
A=a_cycle_that_only_touches_metadata_never_starts_the_next_one
B=retirement_survives_quit_and_scheduled_cycle
try() {
  local name=$1
  cargo test --locked -p ardia-sync --lib --no-run > build.log 2>&1 || { echo "UNEXPECTED: $name does not compile"; grep -aE '^error' -A14 build.log | head -60; return 1; }
  if [ "$name" = "this change" ]; then
    for n in 1 2 3; do
      cargo test --locked -p ardia-sync --lib > "whole$n.log" 2>&1
      echo "$name, whole crate $n: $(grep -a 'test result' "whole$n.log") $(grep -aE '^test .*FAILED$' "whole$n.log" | tr '\n' ' ')"
    done
  fi
  for load in alone "under load"; do
    if [ "$load" = "under load" ]; then
      (while [ ! -f stop.load ]; do cargo test --locked -p ardia-sync --lib store:: > /dev/null 2>&1; done) &
      (while [ ! -f stop.load ]; do cargo test --locked -p ardia-sync --lib commits:: > /dev/null 2>&1; done) &
    fi
    for t in $A $B; do
      failed=0
      for n in $(seq 1 25); do
        cargo test --locked -p ardia-sync --lib "$t" > one.log 2>&1 || { failed=$((failed + 1)); cp one.log "last-$t.log"; }
      done
      echo "$name, $load: $t failed $failed of 25"
      [ $failed = 0 ] || grep -a -A3 "panicked" "last-$t.log" | head -8
    done
  done
  touch stop.load; wait; rm -f stop.load
}
echo "== by name"
try "this change" || bad=1
git apply --whitespace=nowarn win-check/back-to-main.diff || { echo 'UNEXPECTED: cannot go back to main'; exit 1; }
try "main" || bad=1
[ $bad = 0 ] && echo "ALL AS EXPECTED"
exit $bad
