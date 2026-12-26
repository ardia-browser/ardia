#!/usr/bin/env bash
set -uo pipefail
bad=0
cargo test --locked -p ardia-sync --lib --no-run > build.log 2>&1 || { echo '== by name'; echo 'UNEXPECTED: does not compile'; grep -aE '^error' -A14 build.log | head -120; exit 1; }
filter() { grep -a -E "^error|^warning|test result|panicked|FAILED|left:|right:|^  *-->"; }
(cargo clippy --locked -p ardia-sync --all-targets --target-dir target/clippy-o -- -D warnings > clippy.log 2>&1; echo $? > clippy.code) &
cargo test --locked -p ardia-sync --lib oversized > names.log 2>&1 || bad=1
echo "== by name"; grep -aE "^test .*(ok|FAILED)$" names.log; filter < names.log
cargo test --locked -p ardia-sync --lib too_big_to_load 2>&1 | grep -aE "^test .*(ok|FAILED)$|panicked|test result"
echo "== whole crate"; KNOWN="a_cycle_that_only_touches_metadata|retirement_survives_quit"
cargo test --locked -p ardia-sync --no-fail-fast > crate.log 2>&1 || { grep -aE "^test .*FAILED$" crate.log | grep -qvE "$KNOWN" && bad=1; grep -aqE "^test .*FAILED$" crate.log || bad=1; echo "FAILED, looking only for others than: $KNOWN"; }; filter < crate.log
wait; echo "== clippy $(cat clippy.code)"; [ "$(cat clippy.code)" = 0 ] || { bad=1; grep -E "^(error|warning)" -A12 clippy.log | head -80; }
echo "== taken out: the way past an oversized state"
P=crates/ardia-sync/src/commits/past_oversized.rs; cp $P keep.rs
python3 -I - "$P" <<'X' || python "$P"
import sys
p=sys.argv[1]; s=open(p).read(); a="if !matches!(self.problem, Some(OpenError::Oversized(_))) {"; assert s.count(a)==2; open(p,"w").write(s.replace(a,"if true {",1))
X
cargo test --locked -p ardia-sync --lib past_oversized > out.log 2>&1; cp keep.rs $P
grep -aE "^test .*(ok|FAILED)$|called .Result|grown past" out.log | cut -c1-420 | head -20
[ "$(grep -acE '^test .*(over_a_state_too_big|the_reported_747).*FAILED$' out.log)" = 3 ] || { echo "UNEXPECTED: still works without it"; bad=1; }
out() {
  local name=$1 file=$2 from=$3 to=$4 want=$5
  cp "$file" keep.rs
  python3 -I - "$file" "$from" "$to" <<'X' || { echo "UNEXPECTED: $name can't be taken out"; bad=1; return; }
import sys
p,a,b=sys.argv[1:]; s=open(p).read(); assert s.count(a)==1,s.count(a); open(p,"w").write(s.replace(a,b))
X
  cargo test --locked -p ardia-sync --lib "$want" > out.log 2>&1; cp keep.rs "$file"
  if grep -aqE "^test .*$want.*FAILED$" out.log; then echo "ok, without $name fails $want"; else echo "UNEXPECTED: without $name"; grep -aE "^error|test result" -A6 out.log | head -12; bad=1; fi
}
S=crates/ardia-sync/src/store/writer.rs
out "the error of a failed listing" $S '.list(&self.root)
            .map_err(io)?
            .iter()' '.list(&self.root)
            .unwrap_or_default()
            .iter()' only_a_state_too_big
out "the difference between pointer and state" crates/ardia-sync/src/store/writer/past_oversized.rs 'let Some(generation) = read_current(fs.as_ref(), &store.root)? else {' 'let Some(generation) = read_current(fs.as_ref(), &store.root).unwrap_or(None) else {' a_bloated_pointer
for test in turning_recovered_sync_off_twice recovered_sync_can_be_unlocked quitting_after_a_recovery; do
out "the store in use" $P '        self.store.lock().clone()' '        None' $test
done
out "letting go after a failed setup" $P 'store.lock().close();' 'self.store = Some(store);' stays_until_a_new_setup
out "keeping others out until it is saved" $P '        self.store = Some(Arc::new(parking_lot::Mutex::new(store)));' '        let store = Arc::new(parking_lot::Mutex::new(store)); share_recovered(data_dir, &store); self.store = Some(store);' nobody_joins
out "sharing it once it is saved" $P 'share_recovered(&self.data_dir, store);' 'let _ = (store, share_recovered as fn(&Path, &StoreHandle));' nobody_joins
out "leaving out a store closed by now" crates/ardia-sync/src/store/mod.rs "    if !closed.load(std::sync::atomic::Ordering::Acquire) {" "    if true {" closed_before_it_was_shared
[ $bad = 0 ] && echo "ALL AS EXPECTED"
exit $bad
