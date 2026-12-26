#!/usr/bin/env bash
set -uo pipefail
if [ "$(uname)" = Linux ]; then bash probe-held/whole.sh; W=crates/ardia-app/src/plugins/v3/manager_work.rs; O=crates/ardia-app/src/plugins/v3/official.rs
  t() { timeout 420 cargo test --locked -p ardia-app --lib -- command_line_stays_on_tests::an_update_ no_order_of_reads no_order_of_a_folder only_a_plugin_ardia_installed > /tmp/t.txt 2>&1; echo "row: $1: $(grep '^test result' /tmp/t.txt | cut -c1-60)"; grep -E "^error|replaced while|a quit waits for|watched again after|left: .(.mine|without asking|waits for others|left: Ok|two at once|never waited" -A6 /tmp/t.txt | cut -c1-170 | head -9 | sed 's/^/row:   /'; }
  cp $O /tmp/k; sed -i 's/    let turn = package.folders.replace();/    let turn = ();/' $O; cmp -s $O /tmp/k && echo "row: DOESN'T FIT"; t "FAULT an update doesn't wait"; cp /tmp/k $O; cp $W /tmp/w; python3 - $W <<'Q' || echo "row: DOESN'T FIT read"
import sys
p=sys.argv[1]; s=open(p).read(); i=s.index("        let _turn = self.turn.try_lock()"); j=s.index("        });\n",i)+len("        });\n"); open(p,"w").write(s[:i]+s[j:])
Q
  t "FAULT a read takes no turn"; cp /tmp/w $W
  T=crates/ardia-app/src/plugins/v3/hot_reload/mod.rs; cp $T /tmp/h
  h() { python3 - $T "$2" <<'Q' || echo "row: DOESN'T FIT $1"
import sys
p=sys.argv[1]; s=open(p).read(); i=s.index("        let watch = || {\n            if let Some(watcher) = self.watcher.lock().as_ref()"); j=s.index("            None => watch(),\n        }\n",i)+len("            None => watch(),\n        }\n"); open(p,"w").write(s[:i]+sys.argv[2]+s[j:])
Q
  t "FAULT $1"; cp /tmp/h $T; }
  h "the watcher's lock is held while waiting" $'        if let Some(watcher) = self.watcher.lock().clone() {\n            match self.manager.upgrade() {\n                Some(manager) => manager.folders().read(|| watcher.watch(paths)),\n                None => watcher.watch(paths),\n            }\n        }\n'
  h "a stopped watcher is started again" $'        let watcher = self.watcher.lock().clone();\n        if let (Some(watcher), Some(manager)) = (watcher, self.manager.upgrade()) {\n            manager.folders().read(|| watcher.watch(paths));\n        }\n'
  sed -i 's/ && manager.owns_official(id)$//' $T; cmp -s $T /tmp/h && echo "row: DOESN'T FIT ours"; t "FAULT every plugin in that folder counts as official"; cp /tmp/h $T
  L=crates/ardia-app/src/plugins/v3/manager_delivery.rs; cp $L /tmp/l; sed -i 's/        self.show_placed(name, installed.is_ok());/        self.look_at_officials();/' $L; cmp -s $L /tmp/l && echo "row: DOESN'T FIT look"; t "FAULT the update looks itself"; cp /tmp/l $L
  python3 - $O <<'Q' || echo "row: DOESN'T FIT skip"
import sys
p=sys.argv[1]; s=open(p).read(); a="    let place = || {\n        package.go_on()?;\n"; assert s.count(a)==1; open(p,"w").write(s.replace(a,"    let place = || {\n"))
Q
  t "FAULT a skip during the wait is ignored"; cp /tmp/k $O; python3 - $O <<'Q' || echo "row: DOESN'T FIT stage"
import sys
p=sys.argv[1]; s=open(p).read(); a="    let (parsed, pinned) = staged.inspect_err(|_| discard(&stage))?;\n    let turn = package.folders.replace();\n"; assert s.count(a)==1; open(p,"w").write(s.replace(a,"    let turn = package.folders.replace();\n    let (parsed, pinned) = staged.inspect_err(|_| discard(&stage))?;\n"))
Q
  t "FAULT a damaged package waits"; cp /tmp/k $O; 
  Y=crates/ardia-app/src/plugins/v3/official_repair_tests.rs; m() { local b n=0; b=$(cargo test --locked -p ardia-app --lib --no-run 2>&1 | grep -oE 'target/[^)]*' | tail -1); for i in $(seq 15); do for j in 1 2 3 4; do (cd crates/ardia-app && timeout 60 "$OLDPWD/$b" repeated_official_queries > /tmp/m-$j.txt 2>&1; echo $? > /tmp/m-$j.rc) & done; wait; for j in 1 2 3 4; do [ "$(cat /tmp/m-$j.rc)" = 0 ] || n=$((n+1)); done; done; echo "row: $1: $n of 60 runs failed"; [ $n = 0 ]; }
  cp $Y /tmp/y; sed -i '/    bench.manager.settle_shown();/d' $Y; m "counting test without waiting for the earlier check"; cp /tmp/y $Y; m "counting test as it is" || exit 1
  t "as it is"; grep -q "^test result: ok" /tmp/t.txt; exit $?; fi
root=$(cygpath -m "$PWD"); n=$(nproc)
b() { timeout 2400 cargo test --locked -p ardia-app --lib --no-run > build.txt 2>&1; grep -E "^error" -A12 build.txt | head -40 | sed 's/^/row:   /'; local b; b=$(grep -oE 'target[\\/][^)]*\.exe' build.txt | tail -1 | tr '\\' '/'); [ -n "$b" ] && cp "$b" "$1.exe" && echo "row: built $1"; }
b after || exit 1; BASE=4135c542f73574882bc10eb4fec97830c0573a0e; git fetch -q --depth 1 origin "$BASE" && git checkout -q "$BASE" -- crates && ! git diff --quiet HEAD -- crates && ! grep -q "struct Folders" crates/ardia-app/src/plugins/v3/manager_work.rs && echo "row: before = $BASE" || { echo "row: NO BEFORE"; exit 1; }; b before || exit 1; cmp -s before.exe after.exe && { echo "row: BOTH ARE THE SAME"; exit 1; }
cd crates/ardia-app; "$root/after.exe" plugins::v3 folder_watch > "$root/all.txt" 2>&1; echo "row: plugins, after: $(grep '^test result' "$root/all.txt" | cut -c1-90)"; grep -hE "FAILED$|panicked" -A1 "$root/all.txt" | cut -c1-200 | head -16 | sed 's/^/row:   /'
spin=""; for _ in $(seq $((n / 2))); do python3 -c "while True: pass" & spin="$spin $!"; done
one() { "$root/$1.exe" command_line > "$root/r-$1-$2.txt" 2>&1; echo $? > "$root/r-$1-$2.rc"; }
end=$((SECONDS + ${SECS:-420})); k=0; while [ $SECONDS -lt $end ]; do k=$((k+1)); p=(); for j in 1 2; do for s in before after; do one $s $k-$j & p+=($!); done; done; wait "${p[@]}"; done; kill $spin 2>/dev/null
for s in before after; do echo "row: all Command Line tests, half busy, $s: $(grep -L '^0' "$root"/r-$s-*.rc | wc -l) of $(ls "$root"/r-$s-*.rc | wc -l) runs failed"; grep -hE "panicked" -A1 "$root"/r-$s-*.txt | grep -v '^--' | grep -oE "tests.rs:[0-9]+|Access is denied|left:|assertion.*" | sort | uniq -c | sort -rn | head -8 | sed 's/^/row:   /'; done
[ -z "$(grep -L "^0" "$root"/r-after-*.rc)" ] && grep -q "^test result: ok" "$root/all.txt"
