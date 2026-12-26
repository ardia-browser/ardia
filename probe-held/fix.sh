#!/usr/bin/env bash
set -uo pipefail
root=$(cygpath -m "$PWD"); B=crates/ardia-app/src/folder_watch/backend.rs; bad=0
(bash probe-held/again.sh > again.txt 2>&1) & ag=$!
build() { timeout 2400 cargo test --locked -p ardia-app --lib --no-run > build.txt 2>&1; grep -E "^error" -A9 build.txt | head -40 | sed 's/^/row:   /'; local b; b=$(grep -oE 'target[\\/][^)]*\.exe' build.txt | tail -1 | tr '\\' '/'); cp "$b" "$1.exe" && echo "row: built $1 $(sha256sum "$1.exe" | cut -c1-12)"; }
build new || exit 1
cp $B kept.rs; python3 - $B <<'Q'
import sys
p=sys.argv[1]; s=open(p).read(); a="holding.retain(|holding| !holding.ends_by(deadline));"; assert s.count(a)==1; open(p,"w").write(s.replace(a,"holding.clear(); let _ = deadline;"))
Q
build old || exit 1; cp kept.rs $B
wait $ag; grep -E "^row: (renames|other)" again.txt | cut -c1-700
cd crates/ardia-app
for s in new old; do "$root/$s.exe" folder_watch > "$root/fw-$s.txt" 2>&1; echo "row: folder_watch tests, $s: $(grep '^test result' "$root/fw-$s.txt" | cut -c1-90)"; grep -hE "FAILED$|panicked|round [0-9]" "$root/fw-$s.txt" | cut -c1-220 | sed 's/^/row:   /'; done
for _ in $(seq "$(nproc)"); do python3 -c "while True: pass" & done; spin=$(jobs -p)
T=after_every_order_of_steps; one() { "$root/$1.exe" $T > "$root/r-$1-$2.txt" 2>&1; echo $? > "$root/r-$1-$2.rc"; }
end=$((SECONDS + ${SECS:-420})); k=0; while [ $SECONDS -lt $end ]; do k=$((k+1)); p=(); for j in 1 2; do for s in new old; do one $s $k-$j & p+=($!); done; done; wait "${p[@]}"; done; kill $spin 2>/dev/null
for s in new old; do n=0; f=0; for r in "$root"/r-$s-*.rc; do n=$((n+1)); [ "$(cat "$r")" = 0 ] || f=$((f+1)); done; echo "row: busy, $s: $f of $n runs failed"; grep -hE "panicked at" -A1 "$root"/r-$s-*.txt | grep -v '^--' | cut -c1-230 | sort | uniq -c | sort -rn | head -6 | sed 's/^/row:   /'; done
