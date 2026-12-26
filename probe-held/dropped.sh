#!/usr/bin/env bash
set -uo pipefail
if [ "$(uname)" != Darwin ]; then exec bash probe-held/whole.sh; fi
( d=$(mktemp -d); d=$(cd "$d" && pwd -P); mkdir -p "$d/w/deep"; clang -O1 -w -framework CoreServices probe-held/dropped.c -o "$d/p" && "$d/p" "$d/w" ) > /tmp/probe.txt 2>&1 & P=$!
M=crates/ardia-app/src/folder_watch/macos.rs; bad=0
cargo fmt -p ardia-app -- --check > /tmp/f.txt 2>&1 && echo "row: format ok" || { echo "row: FORMAT"; head -30 /tmp/f.txt | sed 's/^/row:   /'; bad=1; }
export CARGO_INCREMENTAL=1
cargo test --locked -p ardia-app --lib --no-fail-fast > /tmp/t.txt 2>&1; r=$?; echo "row: all ardia-app tests, with the fix: exit $r"; grep -E "^error|^test result|FAILED$|panicked" -A6 /tmp/t.txt | head -60 | cut -c1-220 | sed 's/^/row:   /'; [ $r = 0 ] || bad=1
wait $P; cat /tmp/probe.txt
cp $M /tmp/k; python3 - $M <<'Q' || { echo "row: DOESN'T FIT"; bad=1; }
import sys
p=sys.argv[1]; s=open(p).read(); a="inner.report_changed_paths && missed_changes(&state.roots, &changed);"; assert s.count(a)==1; open(p,"w").write(s.replace(a,"false && missed_changes(&state.roots, &changed);"))
Q
cargo test --locked -p ardia-app --lib -- every_dropped_batch > /tmp/t.txt 2>&1; echo "row: WITHOUT the fix: $(grep '^test result' /tmp/t.txt | cut -c1-60)"; grep -E "^error|panicked|left:|right:" -A2 /tmp/t.txt | cut -c1-200 | head -24 | sed 's/^/row:   /'; grep -q "2 failed" /tmp/t.txt || bad=1; cp /tmp/k $M
cargo test --locked -p ardia-app --lib -- every_dropped_batch > /tmp/t.txt 2>&1; echo "row: with it again: $(grep '^test result' /tmp/t.txt | cut -c1-60)"; grep -q "2 passed; 0 failed" /tmp/t.txt || bad=1; bash probe-held/lint.sh; exit $bad
