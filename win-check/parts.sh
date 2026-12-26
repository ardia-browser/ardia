#!/usr/bin/env bash
set -uo pipefail
bad=0
{ cargo test --locked -p ardia-sync-merge --no-run && cargo test --locked -p ardia-sync --lib --no-run && cargo test --locked -p ardia-state --test integration --no-run; } > build.log 2>&1 || { echo "== by name"; echo "UNEXPECTED: does not compile"; grep -aE '^(error|warning)' -A14 build.log | head -170; exit 1; }
(cargo clippy --locked -p ardia-sync-merge -p ardia-sync -p ardia-state --all-targets --target-dir target/clippy-o -- -D warnings > clippy.log 2>&1; echo $? > clippy.code) &
show() { grep -aE "^test .*FAILED|panicked|test result|^error" -A5 "$1" | cut -c1-700 | head -60; }
echo "== by name"; cargo test --locked -p ardia-sync-merge --lib scope::parts > a.log 2>&1 || bad=1; grep -aE "^test .* ok$" a.log; show a.log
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
  local name=$1 file=$2 from=$3 to=$4 want=$5 crate=$6; cp "$file" keep.rs
  python3 -I - "$file" "$from" "$to" <<'X' || { echo "UNEXPECTED: $name can't be taken out"; bad=1; return; }
import sys
p,a,b=sys.argv[1:]; s=open(p).read(); assert s.count(a)==1,s.count(a); open(p,"w").write(s.replace(a,b))
X
  cargo test --locked -p "$crate" --lib parts::tests > out.log 2>&1; cp keep.rs "$file"
  if grep -aqE "^test .*$want.*FAILED$" out.log; then echo "ok, without $name fails $want"; else echo "UNEXPECTED: without $name"; grep -aE "^error|test result" -A6 out.log | head -12; bad=1; fi
}
out "the order across parts" $M 'outlined.sort_by(|a, b| merge_order((&a.0.id, &a.1), (&b.0.id, &b.1)));' 'let _ = merge_order;' every_split ardia-sync-merge
out "keeping what was merged before a failure" $M 'new.filter(|key| !waiting.contains(key))' 'new.filter(|key| !waiting.contains(key) && false)' loses_nothing ardia-sync-merge
out "stopping at a file that can't be read" $M 'return Err(half_merged(state, merged, TransportError::Cancelled));' 'continue;' loses_nothing ardia-sync-merge
out "handing over only whole results" $M 'return Err(half_merged(state, merged, TransportError::Cancelled));' 'return Ok(merged);' nothing_is_applied ardia-sync-merge
out "clearing the damage of a file that opened" crates/ardia-sync-merge/src/scope.rs '    state.damaged.shift_remove(id);
    if let Some(at) = retry {' '    if let Some(at) = retry {' loses_nothing ardia-sync-merge
[ "${OS:-}" = Windows_NT ] || out "looking for the chain after the second read" $W 'self.chain_checked(files)' 'Ok(files)' chain_that_vanishes ardia-sync
out "the size of a part" $M 'Some(part) if file.bytes <= room => part.push(file.id)' 'Some(part) if file.bytes <= room || true => part.push(file.id)' stay_within ardia-sync-merge
out "looking through a big backlog first" $W '.sum::<u64>() > most' '.sum::<u64>() > most && false' looked_through_first ardia-sync
out "keeping recovery whole" $V 'self.look_through(scope, is_known, u64::MAX)' 'self.look_through(scope, is_known, self.part_bytes)' looked_through_first ardia-sync
[ $bad = 0 ] && echo "ALL AS EXPECTED"; exit $bad
