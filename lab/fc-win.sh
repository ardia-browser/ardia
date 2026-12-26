set -uo pipefail
out=$PWD/target/keys; mkdir -p "$out"; v=0.2.53; T=$(cygpath -u "$RUNNER_TEMP"); u=https://github.com/ardia-browser/ardia/releases/download/v$v
(cd "$T" && curl -fsSL --retry 3 -O "$u/Ardia-$v-windows-x64-setup.exe" && curl -fsSL --retry 3 -O "$u/Ardia-$v-windows-x64-setup.exe.sha256" && sha256sum -c "Ardia-$v-windows-x64-setup.exe.sha256") & get=$!
(python -m pip -q install pillow 2>&1 | tail -2) & tools=$!
wait $get || exit 1; wait $tools; echo "STEP tools $?"
cat > "$T/copies.ps1" <<PS
\$ErrorActionPreference='Stop'
\$r = Start-Process "\$env:RUNNER_TEMP\\Ardia-$v-windows-x64-setup.exe" -ArgumentList '/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/CURRENTUSER','/NOICONS',"/DIR=\$env:RUNNER_TEMP\\ardia" -Wait -PassThru; "installer \$(\$r.ExitCode)"
. scripts/windows/gpui-layout.ps1
New-GpuiTestCopy "\$env:RUNNER_TEMP\\ardia" "\$env:RUNNER_TEMP\\app"
(New-Object -ComObject Shell.Application).MinimizeAll()
PS
powershell -NoProfile -ExecutionPolicy Bypass -File "$(cygpath -w "$T/copies.ps1")"; echo "STEP copies $?"
timeout 300 python lab/firstclick.py "$RUNNER_TEMP\\app" "$(cygpath -w "$out")" stable; echo "STEP keys $?"
grep -v "refused pipe" "$out/stable.log" | head -40
exit 0
