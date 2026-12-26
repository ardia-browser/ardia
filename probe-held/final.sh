#!/usr/bin/env bash
set -uo pipefail
root=$(cygpath -m "$PWD"); n=$(nproc)
build() { timeout 2400 cargo test --locked -p ardia-app --lib --no-run > build.txt 2>&1; grep -E "^error" -A12 build.txt | head -40 | cut -c1-200 | sed 's/^/row:   /'; local b; b=$(grep -oE 'target[\\/][^)]*\.exe' build.txt | tail -1 | tr '\\' '/'); [ -n "$b" ] && cp "$b" "$1.exe" && echo "row: built $1 $(sha256sum "$1.exe" | cut -c1-12)"; }
build after || exit 1
M=crates/ardia-app/src/plugins/v3/manager_ops.rs; J=crates/ardia-app/src/plugins/v3/event_journal/disk.rs; cp $M km; cp $J kj
python3 - $M $J <<'Q' || exit 1
import sys
def e(p,a,b):
    s=open(p).read(); assert s.count(a)==1,(p,a,s.count(a)); open(p,"w").write(s.replace(a,b))
e(sys.argv[1],"        drop(serial);\n        let count = all.len();\n","        let count = all.len();\n"); e(sys.argv[1],"        self.pillar_shared.stop();\n        if count > 0 {","        drop(serial);\n        self.pillar_shared.stop();\n        if count > 0 {")
e(sys.argv[2],"            writer.reset();\n            let _ = done.send(());","            let _ = done.send(());")
Q
build faults || exit 1; cp km $M; cp kj $J
git fetch -q --depth 2 origin "$(git rev-parse HEAD)" 2>/dev/null; git checkout -q HEAD^ -- crates && echo "row: before = $(git rev-parse --short HEAD^)" || exit 1; build before || exit 1
cd crates/ardia-app
"$root/after.exe" plugins::v3 folder_watch shared_folders user_scripts config_theme sync_engine > "$root/all.txt" 2>&1; echo "row: neighbours, after: $(grep '^test result' "$root/all.txt" | cut -c1-90)"; grep -hE "FAILED$|panicked" -A1 "$root/all.txt" | cut -c1-200 | head -20 | sed 's/^/row:   /'
"$root/faults.exe" closing_lets_a_folder a_flushed_journal > "$root/f.txt" 2>&1; echo "row: both faults back in:"; grep -hE "FAILED$|^test result|closing held|stays open" "$root/f.txt" | cut -c1-200 | sort -u | sed 's/^/row:   /'
one() { local a=$SECONDS; "$root/$1.exe" "$3" > "$root/$2.txt" 2>&1; echo "$? $((SECONDS - a))" > "$root/$2.rc"; }
phase() { local name=$1 load=$2 secs=$3 t=$4 spin="" k=0 p end; for _ in $(seq "$load"); do python3 -c "while True: pass" & spin="$spin $!"; done
  end=$((SECONDS + secs)); while [ $SECONDS -lt $end ]; do k=$((k+1)); p=(); for j in 1 2; do for s in before after; do one $s "$name-$s-$k-$j" "$t" & p+=($!); done; done; wait "${p[@]}"; done; [ -z "$spin" ] || kill $spin 2>/dev/null
  for s in before after; do echo "row: $name ($load of $n busy), $s: $(cat "$root/$name-$s"-*.rc | awk '{n++; if ($1) f++; t+=$2} END {printf "%d of %d failed, %.0f s each", f, n, t/n}')"; grep -hoE "tests.rs:[0-9]+|Access is denied|still in use|didn.t start|never settled" "$root/$name-$s"-*.txt | sort | uniq -c | sort -rn | head -6 | sed 's/^/row:   /'; done; }
phase half $((n / 2)) 300 after_every_order_of_steps; phase all39 $((n / 2)) 240 command_line; phase full "$n" 700 after_every_order_of_steps
