#!/usr/bin/env bash
set -uo pipefail
root=$(cygpath -m "$PWD"); n=$(nproc); python3 probe-held/slow.py > /dev/null || exit 1
build() { timeout 2400 cargo test --locked -p ardia-app --lib --no-run > build.txt 2>&1; grep -E "^error" -A12 build.txt | head -60 | cut -c1-200 | sed 's/^/row:   /'; local b; b=$(grep -oE 'target[\\/][^)]*\.exe' build.txt | tail -1 | tr '\\' '/'); [ -n "$b" ] && cp "$b" "$1.exe" && echo "row: built $1 $(sha256sum "$1.exe" | cut -c1-12)"; }
build fix || exit 1; W=crates/ardia-platform/src/windows/mod.rs; cp $W kept-w.rs; sed -i 's/ThreadRole::Utility => THREAD_PRIORITY_BELOW_NORMAL/ThreadRole::Utility => 0/' $W; cmp -s $W kept-w.rs && echo "row: PRIORITY NOT CHANGED"; build prio || exit 1; cp kept-w.rs $W
cd crates/ardia-app; "$root/fix.exe" plugins::v3 folder_watch > "$root/all.txt" 2>&1; echo "row: neighbours: $(grep '^test result' "$root/all.txt" | cut -c1-90)"; grep -hE "FAILED$|panicked" -A1 "$root/all.txt" | cut -c1-200 | head -20 | sed 's/^/row:   /'
one() { local a=$SECONDS; "$root/$1.exe" after_every_order_of_steps --nocapture > "$root/$2.txt" 2>&1; echo "$? $((SECONDS - a))" > "$root/$2.rc"; }
phase() { local name=$1 load=$2 secs=$3 spin="" k=0 p end; for _ in $(seq "$load"); do python3 -c "while True: pass" & spin="$spin $!"; done
  end=$((SECONDS + secs)); while [ $SECONDS -lt $end ]; do k=$((k+1)); p=(); for j in 1 2; do for s in fix prio; do one $s "$name-$s-$k-$j" & p+=($!); done; done; wait "${p[@]}"; done; kill $spin 2>/dev/null
  for s in fix prio; do echo "row: $name ($load of $n busy), $s: $(cat "$root/$name-$s"-*.rc | awk '{n++; if ($1) f++; t+=$2} END {printf "%d of %d failed, %.0f s each", f, n, t/n}')"; grep -hE "^(SLOW|REFUSED|STILL)|panicked|never|forever" "$root/$name-$s"-*.txt | sed -E 's/[0-9]+ ms/N ms/; s/\([0-9]+\)//' | cut -c1-170 | sort | uniq -c | sort -rn | head -10 | sed 's/^/row:   /'; done; }
phase half $((n / 2)) 300; phase full "$n" 700
