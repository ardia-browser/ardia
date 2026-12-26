#!/usr/bin/env bash
set -uo pipefail
bad=0
F='cargo test --locked -p ardia-state --test integration'
{ $F --no-run && cargo test --locked -p ardia-sync --lib --no-run; } > build.log 2>&1 || { echo "== by name"; echo "UNEXPECTED: does not compile"; grep -aE '^(error|warning)' -A14 build.log | head -150; exit 1; }
(cargo clippy --locked -p ardia-sync-merge -p ardia-state -p ardia-sync --all-targets --target-dir target/clippy-o -- -D warnings > clippy.log 2>&1; echo $? > clippy.code) &
echo "== by name"; $F sync_refused_values > names.log 2>&1 || bad=1
grep -aE "^test .*(ok|FAILED)$|panicked|test result|after \[|tried " -A3 names.log | cut -c1-600 | head -60
echo "== merge rules"; $F sync_ 2>&1 | grep -aE "FAILED|panicked|test result" -A3 | cut -c1-400
cargo test --locked -p ardia-sync-merge 2>&1 | grep -aE "FAILED|panicked|test result|^error" -A3 | cut -c1-400
echo "== ardia-sync"; KNOWN='a_cycle_that_only_touches_metadata|retirement_survives_quit'
cargo test --locked -p ardia-sync --no-fail-fast > crate.log 2>&1 || { grep -aE '^test .*FAILED$' crate.log | grep -qvE "$KNOWN" && bad=1; grep -aqE '^test .*FAILED$' crate.log || bad=1; }; grep -aE "FAILED|panicked|test result|^error" -A3 crate.log | cut -c1-500
wait; echo "== clippy $(cat clippy.code)"; [ "$(cat clippy.code)" = 0 ] || { bad=1; grep -E "^(error|warning)" -A12 clippy.log | head -80; }
echo "== taken out, one at a time"
out() {
  local name=$1 file=$2 from=$3 to=$4 want=$5 where=${6:-state}
  cp "$file" keep.rs
  python3 -I - "$file" "$from" "$to" <<'X' || { echo "UNEXPECTED: $name can't be taken out"; bad=1; return; }
import sys
p,a,b=sys.argv[1:]; s=open(p).read(); assert s.count(a)==1,s.count(a); open(p,"w").write(s.replace(a,b))
X
  if [ "$where" = state ]; then $F sync_refused_values > out.log 2>&1; else cargo test --locked -p ardia-sync --lib "$want" > out.log 2>&1; fi
  cp keep.rs "$file"
  if grep -aqE "^test .*$want.*FAILED$" out.log; then echo "ok, without $name fails: $(grep -aE '^test .*FAILED$' out.log | sed 's/^test [a-z_]*:*//; s/ \.\.\..*//' | tr '\n' ' ')"; grep -aoE "after \[[^]]*\]" out.log | head -1; else echo "UNEXPECTED: without $name"; grep -aE "^error|test result" -A6 out.log | head -12; bad=1; fi
}
R=crates/ardia-sync-merge/src/apply_batches/refused.rs; S=crates/ardia-sync-merge/src/scope.rs; A=crates/ardia-sync/src/adapters
out "keeping what is the local value" $R '        if here {' '        if here && false {' forgetting_old_refused
out "the second look" $R ' && seen.too_late_to_land {' ' {' forgetting_old_refused
out "the time between looks" $R '>= launch.native_save_ms' '>= 0.0' forgetting_old_refused
out "looking when nothing changed here" $S '&& !super::apply_batches::refused::look_due(state, &prefix, launch)' '' while_nothing_changes
out "starting over when tried again" $R '|key, _| !keys.contains(key));
        }' '|key, _| !keys.contains(key) || true);
        }' tried_again
out "forgetting" $S 'super::apply_batches::refused::forget_refused(state, &prefix, &extraction, look);' 'let _ = (look, super::apply_batches::refused::forget_refused);' keeps_changing_does_not_pile_up
out "forgetting" $S 'super::apply_batches::refused::forget_refused(state, &prefix, &extraction, look);' 'let _ = (look, super::apply_batches::refused::forget_refused);' refused_history_whose_visits sync
out "history waiting until it is loaded" $A/history.rs '            || !data_engine::history_ready(&self.cx, &self.profile)' '' refused_history_whose_visits sync
out "bookmarks waiting until they are loaded" $A/bookmarks.rs '            || state.bookmarks_of(&self.profile).is_none()' '' persistent_apply_refusal sync
[ $bad = 0 ] && echo "ALL AS EXPECTED"
exit $bad
