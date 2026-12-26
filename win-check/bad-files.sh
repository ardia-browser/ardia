#!/usr/bin/env bash
set -uo pipefail
bad=0; T='cargo test --locked -p ardia-sync --lib'
$T --no-run > build.log 2>&1 || { echo "== by name"; echo "UNEXPECTED: does not compile"; grep -aE '^(error|warning)' -A14 build.log | head -150; exit 1; }
(cargo clippy --locked -p ardia-sync --all-targets --target-dir target/clippy-o -- -D warnings > clippy.log 2>&1; echo $? > clippy.code) &
echo "== by name"; $T rejected::tests > names.log 2>&1 || bad=1; grep -aE "^test .*(ok|FAILED)$|panicked|test result" -A3 names.log | cut -c1-500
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
  $T rejected::tests > out.log 2>&1; cp keep.rs "$file"
  if grep -aqE "^test .*$want.*FAILED$" out.log; then echo "ok, without $name fails $want"; else echo "UNEXPECTED: without $name"; grep -aE "^error|test result" -A6 out.log | head -12; bad=1; fi
}
R=crates/ardia-sync/src/vault/rejected.rs; V=crates/ardia-sync/src/vault/mod.rs
out "remembering" $V 'self.rejected.keep(directory.clone(), rejected);' 'drop(rejected);' only_after_a_while
out "reading again after a while" $R '(fresh && ' '((fresh || true) && ' only_after_a_while
out "looking at the file" $R 'Snapshot::of(folder, name) == Some(known.snapshot)' 'Snapshot::of(folder, name).is_some()' that_changes_is_read
out "leaving out files that could not be read" $V 'was_read && ' '(was_read || true) && ' could_not_be_read
out "asking the cloud first" $V 'if self.ubiquity.downloading(&path) {' 'if before.unchanged(id, &folder, &name, now).is_none() && self.ubiquity.downloading(&path) {' the_cloud_has_a_newer_one
out "forgetting a folder that is gone" $V 'let mut before = self.rejected.take(&directory);' 'let mut before = if directory.exists() { self.rejected.take(&directory) } else { InFolder::default() };' a_folder_that_is_gone
[ "${OS:-}" = Windows_NT ] || out "looking through the opened folder" $V 'let snapshot = || Snapshot::of(&folder, name);' 'let snapshot = || Snapshot::of(&Folder::open_read_only(&directory).unwrap(), name);' swapped_in_during_the_read
[ "${OS:-}" = Windows_NT ] || out "one way to tell the age" $V 'listing.damaged.push((id.to_owned(), age_ms(modified)));' 'let _ = modified; listing.damaged.push((id.to_owned(), age_ms(std::fs::metadata(&path).unwrap().modified().ok())));' the_same_age
[ $bad = 0 ] && echo "ALL AS EXPECTED"; exit $bad
