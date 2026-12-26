#!/usr/bin/env bash
set -uo pipefail
bad=0; C=crates/ardia-sync-merge/src/scope/superseded.rs; F=crates/ardia-sync-merge/src/scope.rs
walks() { cargo test --release --locked -p ardia-sync-merge --test prune_interleavings -- --nocapture > "$1" 2>&1; }
show() { grep -aE "^test |complete:|reached:|published write was lost|never reached|removes a file|too many states|^error|test result" "$1" | cut -c1-600 | head -"$2"; }
{ cargo build --locked -p ardia-sync && cargo test --locked -p ardia-sync --lib --no-run; } > b.log 2>&1 || { echo "UNEXPECTED: does not compile"; grep -aE "^(error|warning)" -A14 b.log | head -80; exit 1; }
echo "== every order"; walks w.log || bad=1;  show w.log 30; grep -aq 'could not compile' w.log && { grep -aE '^error' -A14 w.log | head -60; exit 1; }
echo "== whole crate"; cargo test --locked -p ardia-sync-merge > c.log 2>&1 || bad=1; grep -aE "FAILED|panicked|test result|^error" -A3 c.log | cut -c1-300 | head -30
cargo test --locked -p ardia-sync --no-fail-fast > s.log 2>&1 || bad=1; grep -aE "FAILED|panicked|test result|^error" -A3 s.log | cut -c1-300 | head -40
cargo test --locked -p ardia-state --test integration sync_ > t.log 2>&1 || bad=1; grep -aE "FAILED|panicked|test result|^error" -A3 t.log | cut -c1-300 | head -30
cargo test --locked -p ardia-mobile-sync > m.log 2>&1 || bad=1; grep -aE "FAILED|panicked|test result|^error" -A3 m.log | cut -c1-300 | head -20
cargo clippy --locked -p ardia-sync-merge -p ardia-sync --all-targets -- -D warnings > l.log 2>&1 && echo "clippy clean" || { bad=1; grep -E "^(error|warning)" -A12 l.log | head -50; }
out() {
  local name=$1 file=$2 from=$3 to=$4 want=$5; cp "$file" keep.rs
  python3 -I - "$file" "$from" "$to" <<'X' || { echo "UNEXPECTED: $name can't be taken out"; bad=1; return; }
import sys
p,a,b=sys.argv[1:]; s=open(p).read(); assert s.count(a)==1,s.count(a); open(p,"w").write(s.replace(a,b))
X
  walks o.log; cp keep.rs "$file"
  if grep -aqE "$want" o.log; then echo "ok, without $name: $(grep -aoE "$want.{0,120}" o.log | head -1)"; else echo "UNEXPECTED: without $name"; show o.log 14; bad=1; fi
}
echo "== taken out, one at a time"
unit() {
  local name=$1 file=$2 from=$3 to=$4 want=$5; cp "$file" keep.rs
  python3 -I - "$file" "$from" "$to" <<'X' || { echo "UNEXPECTED: $name can't be taken out"; bad=1; return; }
import sys
p,a,b=sys.argv[1:]; s=open(p).read(); assert s.count(a)==1,s.count(a); open(p,"w").write(s.replace(a,b))
X
  cargo test --locked -p ardia-sync --lib cloud_folders > o.log 2>&1; cp keep.rs "$file"
  if grep -aqE "^test .*$want.*FAILED" o.log; then echo "ok, without $name fails $want"; else echo "UNEXPECTED: without $name"; grep -aE "^error|test result" -A6 o.log | head -12; bad=1; fi
}
S=crates/ardia-sync/src
unit "asking the folder" $S/sync_folder.rs 'self.vault.removal_wait(usual)' 'usual' leaves_removing_to_other
unit "waiting a day" $S/policy.rs 'usual.max(OTHERS_REMOVE_FIRST)' 'usual' leaves_removing_to_other
unit "the whole folder name" $S/cloud_folders.rs "rest.is_empty() || rest.starts_with(['/', '\\\\'])" 'rest.len() < 1000' whole_name_matches
out "the longer wait without a snapshot" $F 'let wait = transport.removal_wait(options.prune_grace);
        let ids' 'let wait = options.prune_grace;
        let ids' "removes a file within the grace"
out "the longer wait after a snapshot" $F 'let wait = transport.removal_wait(options.prune_grace);
    let ids' 'let wait = options.prune_grace;
    let ids' "removes a file within the grace"
out "keeping one of two equal snapshots" $C 'dominates(vv, own) && !dominates(own, vv)' 'dominates(vv, own)' "published write was lost"
out "the hour" $C 'now.saturating_sub(file.at) >= prune_grace' 'now.saturating_sub(file.at) >= 0 * prune_grace' "removes a file within the grace"
out "covering the whole log" $C 'covered(vv, (&file.d, file.s.unwrap_or(u64::MAX)))' 'vv.contains_key(&file.d)' "published write was lost"
out "cleaning up for others" $F 'superseded::files(&state.files, now, wait)' 'if newest_snapshot(&state.files, Some(device)).is_some() { superseded::files(&state.files, now, wait) } else { Vec::new() }' "never reached: clean-up for another device"
[ $bad = 0 ] && echo "ALL AS EXPECTED"; exit $bad
