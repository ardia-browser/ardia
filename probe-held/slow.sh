#!/usr/bin/env bash
set -uo pipefail
root=$(cygpath -m "$PWD"); python3 probe-held/slow.py | grep -n "at(" -B1 | cut -c1-110 | sed 's/^/row:   /'
timeout 2400 cargo test --locked -p ardia-app --lib --no-run > build.txt 2>&1; grep -E "^error" -A9 build.txt | head -40 | sed 's/^/row:   /'; b=$(grep -oE 'target[\\/][^)]*\.exe' build.txt | tail -1 | tr '\\' '/'); cp "$b" t.exe || exit 1
cd crates/ardia-app; "$root/t.exe" folder_watch event_journal > "$root/fw.txt" 2>&1; echo "row: folder_watch, journal: $(grep '^test result' "$root/fw.txt" | cut -c1-90)"; grep -hE "FAILED$|panicked" -A1 "$root/fw.txt" | cut -c1-200 | sed 's/^/row:   /'
for _ in $(seq "$(nproc)"); do python3 -c "while True: pass" & done; spin=$(jobs -p)
one() { "$root/t.exe" after_every_order_of_steps --nocapture > "$root/r-$1.txt" 2>&1; echo $? > "$root/r-$1.rc"; }
end=$((SECONDS + ${SECS:-900})); k=0; while [ $SECONDS -lt $end ]; do k=$((k+1)); p=(); for j in 1 2 3 4; do one $k-$j & p+=($!); done; wait "${p[@]}"; done; kill $spin 2>/dev/null
echo "row: failed $(grep -L '^0' "$root"/r-*.rc | wc -l) of $(ls "$root"/r-*.rc | wc -l)"
grep -hE "^(SLOW|AGAIN|STILL|REFUSED)" "$root"/r-*.txt | sed -E 's/[0-9]+ ms/N ms/' | sort | uniq -c | sort -rn | cut -c1-900 | head -30 | sed 's/^/row:   /'
for r in $(grep -L '^0' "$root"/r-*.rc); do echo "row: == $(basename $r)"; grep -E "^(SLOW|AGAIN|STILL|REFUSED)|panicked" "${r%.rc}.txt" | tail -12 | cut -c1-700 | sed 's/^/row:   /'; done
