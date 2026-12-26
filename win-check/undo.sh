#!/usr/bin/env bash
set -uo pipefail
bad=0
{ cargo test --locked -p ardia-sync-merge --no-run && cargo test --locked -p ardia-sync --lib --no-run && cargo test --locked -p ardia-state --test integration --no-run; } > build.log 2>&1 || { echo "== by name"; echo "UNEXPECTED: does not compile"; grep -aE '^(error|warning)' -A14 build.log | head -170; exit 1; }
(cargo clippy --locked -p ardia-sync-merge -p ardia-sync -p ardia-state --all-targets --target-dir target/clippy-o -- -D warnings > clippy.log 2>&1; echo $? > clippy.code) &
show() { grep -aE "^test .*FAILED|panicked|test result|^error" -A5 "$1" | cut -c1-700 | head -60; }
echo "== by name"; cargo test --locked -p ardia-sync-merge --lib scope:: > a.log 2>&1 || bad=1; grep -aE "^test .*(parts|interrupted).* ok$" a.log; show a.log
cargo test --locked -p ardia-sync --lib vault::parts > b.log 2>&1 || bad=1; grep -aE "^test .* ok$" b.log; show b.log
echo "== merge rules"; cargo test --locked -p ardia-sync-merge > c.log 2>&1 || bad=1; show c.log
cargo test --locked -p ardia-state --test integration sync_ > d.log 2>&1 || bad=1; show d.log
KNOWN='a_cycle_that_only_touches_metadata|retirement_survives_quit'
echo "== ardia-sync"; cargo test --locked -p ardia-sync --no-fail-fast > e.log 2>&1 || { grep -aE '^test .*FAILED$' e.log | grep -qvE "$KNOWN" && bad=1; grep -aqE '^test .*FAILED$' e.log || bad=1; }; show e.log
echo "== phones' core"; cargo test --locked -p ardia-mobile-sync > f.log 2>&1 || bad=1; show f.log
wait; echo "== clippy $(cat clippy.code)"; [ "$(cat clippy.code)" = 0 ] || { bad=1; grep -E "^(error|warning)" -A12 clippy.log | head -80; }
echo "== taken out, one at a time"
M=crates/ardia-sync-merge/src/scope/parts.rs; V=crates/ardia-sync/src/vault/mod.rs; W=crates/ardia-sync/src/vault/parts.rs
out() {
  [ -z "${ONLY:-}" ] || [ "$ONLY" = "$1" ] || return 0
  local name=$1 file=$2 from=$3 to=$4 want=$5 crate=$6; cp "$file" keep.rs
  python3 -I - "$file" "$from" "$to" <<'X' || { echo "UNEXPECTED: $name can't be taken out"; bad=1; return; }
import sys
p,a,b=sys.argv[1:]; s=open(p).read(); assert s.count(a)==1,s.count(a); open(p,"w").write(s.replace(a,b))
X
  cargo test --locked -p "$crate" --lib "$want" > out.log 2>&1; cp keep.rs "$file"
  if grep -aqE "^test .*$want.*FAILED$" out.log; then echo "ok, without $name fails $want"; else echo "UNEXPECTED: without $name"; grep -aE "^error|test result" -A6 out.log | head -12; bad=1; fi
}
I=crates/ardia-sync-merge/src/scope/interrupted.rs; C=crates/ardia-sync-merge/src/scope.rs; L=crates/ardia-sync/src/links.rs
out "the order across parts" $M 'outlined.sort_by(|a, b| merge_order((&a.0.id, &a.1), (&b.0.id, &b.1)));' 'let _ = merge_order;' every_split ardia-sync-merge
out "the size of a part" $M 'Some(part) if file.bytes <= room => part.push(file.id)' 'Some(part) if file.bytes <= room || true => part.push(file.id)' stay_within ardia-sync-merge
out "undoing an interrupted round" $I '        before.put_back(state);' '        drop(before);' leaves_no_trace ardia-sync-merge
out "putting replaced records back" $I '        for (key, old) in replaced {' '        for (key, old) in Replaced::new() {' leaves_no_trace ardia-sync-merge
out "taking new records out again" $I '            .retain(|key, _| !matches!(replaced.get(key), Some(None)));' '            .retain(|_, _| true);' leaves_no_trace ardia-sync-merge
out "keeping values that are removed in bulk" crates/ardia-sync-merge/src/scope/drops.rs '        self.keep_dropped(keys);' '' leaves_no_trace ardia-sync-merge
out "keeping the first old value" $I '            && !replaced.contains_key(key)' '            && (!replaced.contains_key(key) || true)' leaves_no_trace ardia-sync-merge
for field in skipped_oversized vv extra files seen; do
  out "putting $field back" $I "        state.$field = self.$field;" "        drop(self.$field);" leaves_no_trace ardia-sync-merge
done
out "holding changes back for a lost file" $C 'let mut held_apply = state.waits_for_lost_files();' 'let mut held_apply = false;' takes_back_between ardia-sync-merge
out "giving up on a lost file after a day" $I '!found && file.waited <= give_up' '!found && (give_up > 0 || file.waited < 0)' for_a_day_at_most ardia-sync-merge
out "keeping files that are gone from the list" $C 'state.forget_found_files(&read, options.damaged_give_up);' 'let not_missing: Vec<String> = state.runtime.lost.keys().filter(|id| !pending.contains(id) && !unreadable.contains(id)).cloned().collect(); state.forget_found_files(&not_missing, options.damaged_give_up);' takes_back_between ardia-sync-merge
out "letting go of a file whose content is merged" $I ' || file.place.is_merged(self)' '' takes_back_between ardia-sync-merge
out "adding nothing when the clock is set back" $I 'now.saturating_sub(file.checked).max(0)' 'now.saturating_sub(file.checked).abs()' neither_ends_the_hold ardia-sync-merge
out "keeping the time already waited" $I '            file.waited += now' '            file.waited = if now < file.checked { 0 } else { file.waited } + now' neither_ends_the_hold ardia-sync-merge
out "counting on from the last round" $I '            file.checked = now;' '' clock_set_back ardia-sync-merge
out "counting failed rounds" $C '    state.count_waiting(now());' '    if !transport.overview_known(scope, &state.files).is_err() { state.count_waiting(now()); }' neither_ends_the_hold ardia-sync-merge
out "reading at once after 3 interruptions" $I '>= MOST_INTERRUPTIONS;' '> 1_000 + MOST_INTERRUPTIONS;' again_and_again ardia-sync-merge
out "pairing only with whole results" $L '    if app.waits_for_lost_files() {' '    if false && app.waits_for_lost_files() {' no_profile_is_paired ardia-sync
[ "${OS:-}" = Windows_NT ] || out "looking for the chain after the second read" $W 'self.chain_checked(files)' 'Ok(files)' chain_that_vanishes ardia-sync
out "looking through a big backlog first" $W '.sum::<u64>() > most' '.sum::<u64>() > most && false' looked_through_first ardia-sync
out "keeping recovery whole" $V 'self.look_through(scope, is_known, u64::MAX)' 'self.look_through(scope, is_known, self.part_bytes)' looked_through_first ardia-sync
[ $bad = 0 ] && echo "ALL AS EXPECTED"; exit $bad
