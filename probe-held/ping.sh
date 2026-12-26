#!/usr/bin/env bash
set -uo pipefail
root=$(cygpath -m "$PWD"); python3 probe-held/slow.py > /dev/null && python3 probe-held/ping.py || exit 1
timeout 2400 cargo test --locked -p ardia-app --lib --no-run > build.txt 2>&1; grep -E "^error" -A9 build.txt | head -30 | sed 's/^/row:   /'; b=$(grep -oE 'target[\\/][^)]*\.exe' build.txt | tail -1 | tr '\\' '/'); [ -n "$b" ] && cp "$b" t.exe || exit 1
cd crates/ardia-app; n=$(nproc)
one() { local a=$SECONDS; "$root/t.exe" after_every_order_of_steps --nocapture > "$root/$1.txt" 2>&1; echo "$? $((SECONDS - a))" > "$root/$1.rc"; }
phase() { local name=$1 load=$2 secs=$3 spin="" k=0 p end; for _ in $(seq "$load"); do python3 -c "while True: pass" & spin="$spin $!"; done
  end=$((SECONDS + secs)); while [ $SECONDS -lt $end ]; do k=$((k+1)); p=(); for j in 1 2 3 4; do one "$name-$k-$j" & p+=($!); done; wait "${p[@]}"; done; [ -z "$spin" ] || kill $spin 2>/dev/null
  echo "row: $name ($load of $n processors kept busy): $(cat "$root/$name"-*.rc | awk '{n++; if ($1) f++; t+=$2} END {printf "%d of %d failed, %.0f s each", f, n, t/n}')"
  grep -hE "^(SLOW (let_go|begin)|PING|REFUSED|STILL)" "$root/$name"-*.txt | cut -c1-420 | head -14 | sed 's/^/row:   /'; }
phase calm 0 60; phase half $((n / 2)) 240; phase full "$n" 540
