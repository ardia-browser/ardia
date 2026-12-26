#!/usr/bin/env bash
set -uo pipefail
M=crates/ardia-app/src/plugins/v3/manager_ops.rs; J=crates/ardia-app/src/plugins/v3/event_journal/disk.rs; bad=0
cargo fmt -p ardia-app -- --check > /tmp/f.txt 2>&1 && echo "row: format ok" || { echo "row: FORMAT"; head -20 /tmp/f.txt; bad=1; }
t() { timeout 1800 cargo test --locked -p ardia-app --lib -- closing a_flushed_journal quitting > /tmp/t.txt 2>&1; echo "row: $1: $(grep '^test result' /tmp/t.txt | cut -c1-60)"; grep -E "^error|FAILED$|waited for each other|stays open|while closing" -A4 /tmp/t.txt | cut -c1-170 | head -14 | sed 's/^/row:   /'; }
for i in 1 2 3; do t "as it is"; done; grep -q "0 failed" /tmp/t.txt || bad=1
f() { cp "$2" /tmp/k; python3 - "$2" "${@:3}" <<'Q' || { echo "row: DOESN'T FIT $1"; bad=1; return; }
import sys
p=sys.argv[1]; s=open(p).read(); r=sys.argv[2:]
for a,b in zip(r[::2],r[1::2]): assert s.count(a)==1,(a,s.count(a)); s=s.replace(a,b)
open(p,"w").write(s)
Q
  t "FAULT $1"; grep -q "[1-9][0-9]* failed" /tmp/t.txt && echo "row: noticed" || { echo "row: NOT NOTICED"; bad=1; }; cp /tmp/k "$2"; }
f "the folder change waits for the turn during a quit" $M $'        let Some(_serial) = self.turn_unless_closing() else {\n            return;\n        };\n' $'        let _serial = self.lifecycle.lock();\n'
f "a saved journal stays open" $J $'            writer.reset();\n            let _ = done.send(());' $'            let _ = done.send(());'
f "a turn that came after closing began is used" crates/ardia-app/src/plugins/v3/manager_work.rs '                return (!self.closing()).then_some(turn);' '                return Some(turn);'
bash probe-held/lint.sh; exit $bad
