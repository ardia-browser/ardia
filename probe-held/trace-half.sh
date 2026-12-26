#!/usr/bin/env bash
set -uo pipefail
out=$PWD/target/held; mkdir -p "$out"; root=$(cygpath -m "$PWD")
if [ -n "${AGENT_DOWNLOADS:-}" ] && t=$(find "$(cygpath -u "$AGENT_DOWNLOADS")" -name artifact.tgz 2>/dev/null | head -1) && [ -n "$t" ]; then mkdir -p in; tar -xzf "$t" -C in; cp "$(find in -name tests.exe | head -1)" "$out/tests.exe"
else [ -z "${PATCH:-}" ] || python3 "$PATCH"; timeout 2400 cargo test --locked -p ardia-app --lib --no-run > build.txt 2>&1; grep -E "^error" -A8 build.txt | head -40; B=$(grep -oE 'target[\\/][^)]*\.exe' build.txt | tail -1 | tr '\\' '/'); cp "$B" "$out/tests.exe" || exit 1; fi
(cd crates/ardia-app && "$out/tests.exe" folder_watch > "$root/fw.txt" 2>&1; echo "row: folder_watch: $(grep "^test result" "$root/fw.txt" | cut -c1-90)"; grep -hE "FAILED$|panicked" -A1 "$root/fw.txt" | cut -c1-200 | sed "s/^/row:   /")
echo "row: built $(sha256sum "$out/tests.exe" | cut -c1-12), $(nproc) processors"
powershell -NoProfile -Command 'Get-MpComputerStatus | Select-Object AMRunningMode,RealTimeProtectionEnabled,OnAccessProtectionEnabled | Format-List; Get-Process | Where-Object { $_.Name -match "MsMp|Search|Defender|NisSrv" } | Select-Object Id,Name | Format-Table -HideTableHeaders' 2>&1 | grep -v '^\s*$' | sed 's/^/row:   /'
export MSYS_NO_PATHCONV=1
cd crates/ardia-app
for _ in $(seq "${LOAD:-4}"); do python3 -c "while True: pass" & done; spin=$(jobs -p)
one() { "$out/tests.exe" "$2" > "$root/r-$1.txt" 2>&1; echo $? > "$root/r-$1.rc"; }
bad=0; all=0; end=$((SECONDS + ${SECS:-240})); k=0
while [ $SECONDS -lt $end ] && [ $bad -lt "${WANT:-3}" ]; do k=$((k + 1)); rm -f "$root"/r-*
  logman start held -p Microsoft-Windows-Kernel-File 0x1cf0 0xff -o "$(cygpath -w "$out/held.etl")" -bs 1024 -nb 64 512 -ets > "$root/lm.txt" 2>&1 || { cat "$root/lm.txt"; break; }
  p=(); for j in 1 2 3 4; do one $j "${TESTS:-after_every_order_of_steps}" & p+=($!); done; wait "${p[@]}"; logman stop held -ets > /dev/null 2>&1
  failed=$(grep -L '^0' "$root"/r-*.rc | wc -l); all=$((all + 4)); echo "row: round $k: $failed of 4 failed"; grep -hE "panicked at" -A1 "$root"/r-*.txt | grep -v '^--' | cut -c1-230 | sed 's/^/row:   /'
  if [ "$failed" -gt 0 ]; then bad=$((bad + failed)); powershell -NoProfile -Command 'Get-CimInstance Win32_Process | ForEach-Object { "$($_.ProcessId) $($_.Name)" }' > "$root/procs.txt"
    kill $spin 2>/dev/null; tracerpt "$(cygpath -w "$out/held.etl")" -o "$(cygpath -w "$root/held.xml")" -of XML -y > "$root/tr.txt" 2>&1 || tail -3 "$root/tr.txt"
    ls -la "$root/held.xml" | cut -c1-120; [ "$failed" = 0 ] || python3 "$root/probe-held/refused.py" "$root/held.xml" 2>&1 | cut -c1-700 | sed 's/^/row:   /'; rm -f "$root/held.xml"
    for _ in $(seq "${LOAD:-4}"); do python3 -c "while True: pass" & done; spin=$(jobs -p); fi
  rm -f "$out/held.etl"
done
rm -f "$out/tests.exe"; kill $spin 2>/dev/null; echo "row: $bad of $all runs failed"; exit 0
