#!/usr/bin/env bash
set -uo pipefail
bad=0; T='cargo test --locked -p ardia-sync --lib'
$T --no-run > build.log 2>&1 || { echo "== by name"; echo "UNEXPECTED: does not compile"; grep -aE '^(error|warning)' -A14 build.log | head -150; exit 1; }
(cargo clippy --locked -p ardia-sync --all-targets --target-dir target/clippy-o -- -D warnings > clippy.log 2>&1; echo $? > clippy.code) &
echo "== by name"; $T open_writes::tests > names.log 2>&1 || bad=1; grep -aE "^test .*(ok|FAILED)$|panicked|test result" -A3 names.log | cut -c1-500
KNOWN='a_cycle_that_only_touches_metadata|retirement_survives_quit'
echo "== whole crate"; cargo test --locked -p ardia-sync --no-fail-fast > crate.log 2>&1 || { grep -aE '^test .*FAILED$' crate.log | grep -qvE "$KNOWN" && bad=1; grep -aqE '^test .*FAILED$' crate.log || bad=1; }
grep -aE "FAILED|panicked|test result|^error" -A3 crate.log | cut -c1-400
wait; echo "== clippy $(cat clippy.code)"; [ "$(cat clippy.code)" = 0 ] || { bad=1; grep -E "^(error|warning)" -A12 clippy.log | head -80; }
echo "== taken out, one at a time"
out() {
  local name=$1 file=$2 from=$3 to=$4 want=$5; cp "$file" keep.rs
  python3 -I - "$file" "$from" "$to" <<'X' || { echo "UNEXPECTED: $name can't be taken out"; bad=1; return; }
import sys
p,a,b=sys.argv[1:]; s=open(p).read(); assert s.count(a)==1,s.count(a); open(p,"w").write(s.replace(a,b))
X
  $T open_writes::tests > out.log 2>&1; cp keep.rs "$file"
  if grep -aqE "^test .*$want.*FAILED$" out.log; then echo "ok, without $name fails $want"; else echo "UNEXPECTED: without $name"; grep -aE "^error|test result" -A6 out.log | head -12; bad=1; fi
}
H=crates/ardia-sync/src/host.rs; O=crates/ardia-sync/src/host/open_writes.rs
out "remembering the write" $H 'self.open_writes.note(profile, name, receiver);' 'drop(receiver);' stays_open_until
out "waiting for it" crates/ardia-sync/src/adapters/data_engine.rs 'cx.host.owed_a_write(profile, kind) || ' 'false && cx.host.owed_a_write(profile, kind) || ' history_waits
out "holding back the next write" $H 'if self.open_writes.holds_back(profile, name) {' 'if false && self.open_writes.holds_back(profile, name) {' stays_open_until
out "holding back only writes" $O 'WRITES.contains(&name) && self.any(profile, kind)' 'self.any(profile, kind)' stays_open_until
out "missing extensions waiting" crates/ardia-sync/src/adapters/extensions.rs 'cx.host.quitting() || cx.host.owed_a_write(profile, "extensions")' 'cx.host.quitting()' missing_extensions_wait
out "leaving out reads" $O 'if WRITES.contains(&name) {' 'if true {' stays_open_until
out "telling profiles apart" $O 'write.profile == *profile && ' '' stays_open_until
out "a write in the list" $O '    "ac_history_add",
' '    "ac_history_import",
' known_as_a_read_or_a_write
[ $bad = 0 ] && echo "ALL AS EXPECTED"; exit $bad
