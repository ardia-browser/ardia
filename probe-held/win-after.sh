#!/usr/bin/env bash
set -uo pipefail
root=$(cygpath -m "$PWD"); n=$(nproc); timeout 2400 cargo test --locked -p ardia-app --lib --no-run > build.txt 2>&1; grep -E "^error" -A12 build.txt | head -40 | sed 's/^/row:   /'; b=$(grep -oE 'target[\\/][^)]*\.exe' build.txt | tail -1 | tr '\\' '/'); [ -n "$b" ] && cp "$b" t.exe || exit 1
cd crates/ardia-app; "$root/t.exe" > "$root/all.txt" 2>&1; echo "row: all ardia-app tests on Windows: $(grep '^test result' "$root/all.txt" | cut -c1-90)"; grep -hE "FAILED$|panicked" -A1 "$root/all.txt" | cut -c1-200 | head -24 | sed 's/^/row:   /'
spin=""; for _ in $(seq $((n / 2))); do python3 -c "while True: pass" & spin="$spin $!"; done
end=$((SECONDS + 240)); k=0; while [ $SECONDS -lt $end ]; do k=$((k+1)); p=(); for j in 1 2 3 4; do ("$root/t.exe" after_every_order_of_steps > "$root/r-$k-$j.txt" 2>&1; echo $? > "$root/r-$k-$j.rc") & p+=($!); done; wait "${p[@]}"; done; kill $spin 2>/dev/null
echo "row: half busy: $(grep -L '^0' "$root"/r-*.rc | wc -l) of $(ls "$root"/r-*.rc | wc -l) failed"; grep -hE "panicked" -A1 "$root"/r-*.txt | cut -c1-200 | sort | uniq -c | head -8 | sed 's/^/row:   /'
[ -z "$(grep -L '^0' "$root"/r-*.rc)" ] && grep -q "^test result: ok" "$root/all.txt"
