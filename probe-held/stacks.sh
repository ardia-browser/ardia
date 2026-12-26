#!/usr/bin/env bash
set -uo pipefail
root=$(cygpath -m "$PWD"); mkdir -p target/stacks; export STACKS=$root/target/stacks
find_cdb() { find "/c/Program Files (x86)/Windows Kits" "/c/Program Files/Windows Kits" -path '*x64*' -name cdb.exe 2>/dev/null | head -1; }
c=$(find_cdb); [ -n "$c" ] || { choco install -y windows-sdk-10-version-2004-windbg --no-progress > ch.txt 2>&1 || tail -3 ch.txt; c=$(find_cdb); }; echo "row: cdb ${c:-MISSING}"; [ -n "$c" ] || exit 1; export CDB=$(cygpath -m "$c")
python3 probe-held/slow.py > /dev/null && python3 probe-held/stacks.py || exit 1
export CARGO_PROFILE_TEST_DEBUG=line-tables-only
timeout 3000 cargo test --locked -p ardia-app --lib --no-run > build.txt 2>&1; grep -E "^error" -A9 build.txt | head -30 | sed 's/^/row:   /'; b=$(grep -oE 'target[\\/][^)]*\.exe' build.txt | tail -1 | tr '\\' '/'); [ -n "$b" ] || exit 1; t=$root/$b
cd crates/ardia-app
for _ in $(seq "$(nproc)"); do python3 -c "while True: pass" & done; spin=$(jobs -p)
one() { "$t" after_every_order_of_steps --nocapture > "$root/r-$1.txt" 2>&1; echo $? > "$root/r-$1.rc"; }
end=$((SECONDS + ${SECS:-900})); k=0; while [ $SECONDS -lt $end ] && [ "$(ls "$STACKS" | wc -l)" -lt 3 ]; do k=$((k+1)); p=(); for j in 1 2 3 4; do one $k-$j & p+=($!); done; wait "${p[@]}"; done; kill $spin 2>/dev/null
echo "row: failed $(grep -L '^0' "$root"/r-*.rc | wc -l) of $(ls "$root"/r-*.rc | wc -l), stacks $(ls "$STACKS" | wc -l)"
python3 - "$STACKS" <<'Q'
import glob, re, sys
for f in sorted(glob.glob(sys.argv[1]+"/*.txt")):
    t=open(f,errors="replace").read(); print("row: ==", f.split("stacks")[-1])
    for part in re.split(r"\n(?=[.# ]*\s*\d+\s+Id: )", t)[1:]:
        head=part.splitlines()[0]; fr=[l.strip() for l in part.splitlines()[2:] if l.strip()]
        if any("notify" in l or "folder_watch" in l for l in fr) or "notify" in head: print("row:  ", head.strip()[:90]); print("row:      "+" < ".join(re.sub(r"^.*?!","",l)[:80] for l in fr[:16]))
Q
