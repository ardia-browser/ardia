#!/usr/bin/env bash
set -uo pipefail
root=$(cygpath -m "$PWD"); T0=crates/ardia-app/src/folder_watch/notify_backend/tests.rs; cp $T0 kept-t.rs
cat probe-held/spin.rs >> $T0; python3 probe-held/slow.py > /dev/null || exit 1
timeout 2400 cargo test --locked -p ardia-app --lib --no-run > build.txt 2>&1; grep -E "^error" -A9 build.txt | head -40 | sed 's/^/row:   /'; b=$(grep -oE 'target[\\/][^)]*\.exe' build.txt | tail -1 | tr '\\' '/'); cp "$b" t.exe || exit 1
cd crates/ardia-app
for i in 1 2; do "$root/t.exe" probe_spin --nocapture --test-threads=1 2>&1 | grep -E "^SPIN|panicked|SLOW" | cut -c1-240 | sed 's/^/row:   /'; done
"$root/t.exe" plugins::v3 folder_watch --skip probe_ > "$root/fw.txt" 2>&1; echo "row: plugins, folder_watch: $(grep '^test result' "$root/fw.txt" | cut -c1-90)"; grep -hE "FAILED$|panicked" -A1 "$root/fw.txt" | cut -c1-200 | sed 's/^/row:   /'
for _ in $(seq "$(nproc)"); do python3 -c "while True: pass" & done; spin=$(jobs -p)
one() { "$root/t.exe" after_every_order_of_steps --nocapture > "$root/r-$1.txt" 2>&1; echo $? > "$root/r-$1.rc"; }
end=$((SECONDS + ${SECS:-600})); k=0; while [ $SECONDS -lt $end ]; do k=$((k+1)); p=(); for j in 1 2 3 4; do one $k-$j & p+=($!); done; wait "${p[@]}"; done; kill $spin 2>/dev/null
echo "row: failed $(grep -L '^0' "$root"/r-*.rc | wc -l) of $(ls "$root"/r-*.rc | wc -l)"
grep -hE "^(SLOW|AGAIN|STILL|REFUSED)" "$root"/r-*.txt | sed -E 's/[0-9]+ ms/N ms/' | sort | uniq -c | sort -rn | cut -c1-300 | head -20 | sed 's/^/row:   /'
for r in $(grep -L '^0' "$root"/r-*.rc); do echo "row: == $(basename $r)"; grep -E "^(SLOW|AGAIN|STILL|REFUSED)|panicked" "${r%.rc}.txt" | tail -8 | cut -c1-400 | sed 's/^/row:   /'; done
