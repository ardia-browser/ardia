#!/usr/bin/env bash
set -uo pipefail
bad=0
F=crates/ardia-sync/src/adapters/passwords.rs
filter() { grep -a -E "^error|^warning|test result|panicked|left:|right:|\.\.\. FAILED"; }
echo "== clippy"
cargo clippy --locked -p ardia-sync --all-targets -- -D warnings > clippy.log 2>&1 && echo clean || { bad=1; grep -E "^(error|warning)" -A8 clippy.log | head -60; }
echo "== passwords by name"
cargo test --locked -p ardia-sync --lib adapters::passwords 2>&1 | grep -a -E "^test .*(ok|FAILED)$|test result|^error" | tee names.log
grep -q "test result: ok" names.log || bad=1
[ "$(grep -c 'refused_writes.*ok$' names.log)" = 4 ] || { echo "UNEXPECTED: not four refused tests"; bad=1; }
echo "== the whole crate"
cargo test --locked -p ardia-sync 2>&1 | filter | tee crate.log
grep -q "FAILED\|^error" crate.log && bad=1
echo "== taken out: the rest"
cp "$F" keep.rs
python3 - "$F" "if self.rests(&targets) {" "if false && self.rests(&targets) {" <<'P' || python "$F"
import sys
p,a,b=sys.argv[1:]; s=open(p).read(); assert s.count(a)==1; open(p,"w").write(s.replace(a,b))
P
cargo test --locked -p ardia-sync --lib refused_writes 2>&1 | filter | tee out.log
grep -q "refused_writes_rest_and.*FAILED" out.log || { echo "UNEXPECTED: nothing fails without the rest"; bad=1; }
cp keep.rs "$F"
[ $bad = 0 ] && echo "ALL AS EXPECTED"
exit $bad
