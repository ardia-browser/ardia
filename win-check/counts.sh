#!/usr/bin/env bash
set -uo pipefail
bad=0
COUNTS=a_setting_whose_own_step_is_refused_is_never_shown_as_applied
CRASHES=a_setting_that_crashes_while_it_is_saved_never_holds_up_the_next_one_or_a_quit
NEW=a_setting_queued_while_another_is_saved_is_counted_where_the_first_one_is
E=crates/ardia-sync/src/setting_edits.rs; S=crates/ardia-sync/src/settings_commit_tests.rs
build() {
  cargo test --locked -p ardia-sync --lib --no-run > build.log 2>&1 || { echo "UNEXPECTED: does not compile"; grep -aE '^error' -A14 build.log | head -80; exit 1; }
  BIN=$PWD/$(grep -aoE 'target[^ )]*/ardia_sync-[0-9a-f]+' build.log | tail -1)
  [ -x "$BIN" ] || BIN=$(grep -aoE '/[^ )]*/ardia_sync-[0-9a-f]+' build.log | tail -1)
  [ -x "$BIN" ] || { echo "UNEXPECTED: no test binary"; tail -4 build.log; exit 1; }
}
beside_each_other() {
  local name=$1 rounds=$2 failed=0 n; rm -f failed.*
  for n in $(seq 1 "$rounds"); do
    for lane in 1 2 3; do
      (cd crates/ardia-sync && "$BIN" --test-threads 8 "$COUNTS" "$CRASHES" every_order_of) > "one.$lane" 2>&1 || cp "one.$lane" "failed.$n.$lane" &
    done
    wait
  done
  failed=$(find . -maxdepth 1 -name 'failed.*' | wc -l | tr -d ' ')
  echo "MEASURED $name: failed in $failed of $((rounds * 3)) runs, 3 at a time"
  cat failed.* 2>/dev/null | grep -aE "^test .*FAILED$|^  left|^ right" | sort | uniq -c
  FAILED=$failed
}
echo "== by name"
build
cargo test --locked -p ardia-sync --lib settings_commit_tests > names.log 2>&1 || bad=1; grep -aE "FAILED|panicked|test result" -A3 names.log
beside_each_other "with the fix" 100; [ "$FAILED" = 0 ] || bad=1
echo "== whole crate"
for n in 1 2 3; do cargo test --locked -p ardia-sync > whole.log 2>&1 || bad=1; grep -aE "FAILED|panicked|test result" -A3 whole.log; done
cargo clippy --locked -p ardia-sync --all-targets -- -D warnings > clippy.log 2>&1; c=$?; echo "== clippy $c"; [ $c = 0 ] || { bad=1; grep -E "^error" -A12 clippy.log | head -50; }
echo "== taken out"
cp $E keep.e; cp $S keep.s
python3 -I - $E <<'X' || bad=1
import sys
p=sys.argv[1]; t=open(p).read()
a=t.index("        ardia_telemetry::counted::utility_under("); b=t.index("    }\n", a)
t=t[:a]+'        std::thread::Builder::new()\n            .name("ardia-sync-settings".into())\n            .spawn(move || me.drain_setting_edits())\n            .map(|_| ())\n'+t[b:]
open(p,"w").write(t)
X
build
(cd crates/ardia-sync && "$BIN" "$NEW") > out.log 2>&1 && { echo "UNEXPECTED: the new test passes without the fix"; bad=1; } || { echo "ok, without the fix fails $NEW"; grep -aE "^  left|^ right" out.log; }
sed -i 's/start_isolated(true)/start_shared(true)/' $S
build
beside_each_other "before" 100; [ "$FAILED" != 0 ] || { echo "UNEXPECTED: not reproduced"; bad=1; }
cp keep.e $E; cp keep.s $S
[ $bad = 0 ] && echo "ALL AS EXPECTED"; exit $bad
