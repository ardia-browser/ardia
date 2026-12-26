set -uo pipefail
out=$PWD/target/bm-win; mkdir -p "$out"; T=$(cygpath -u "$RUNNER_TEMP"); D=$(cygpath -u "$AGENT_DOWNLOADS"); dll=target/x86_64-pc-windows-msvc/ci-package/ardia_app_host.dll
old=$(find "$D" -name artifact.tgz 2>/dev/null | head -1)
if [ -n "$old" ]; then mkdir -p "$(dirname "$dll")"; tar -xzf "$old" -C "$T"; cp "$(find "$T" -name ardia_app_host.dll | head -1)" "$dll"; echo "STEP reuse $?"
else CARGO_INCREMENTAL=0 cargo build --locked --profile ci-package -p ardia-app-host --target x86_64-pc-windows-msvc > "$out/build.log" 2>&1; b=$?; echo "STEP build $b"; [ $b = 0 ] || { grep -A12 "^error" "$out/build.log" | head -40; exit 1; }; cp "$dll" "$out/"; fi
z=$(find "$D" -name 'ardia-chromium-win-x64.zip' | head -1); echo "engine $z"; mkdir -p "$T/engine"; (cd "$T/engine" && 7z x -y "$(cygpath -w "$z")" > /dev/null); echo "STEP unzip $?"; e=$(dirname "$(find "$T/engine" -name chrome.dll | head -1)"); echo "dir $e"
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/windows/assemble-gpui.ps1 -Engine "$(cygpath -w "$e")" -AppDll "$(cygpath -w "$PWD/$dll")" -Out "$(cygpath -w "$T/patched")" -NoUboSeed -TestBuild -LauncherName Ardia.exe -Version 0.2.54 2>&1 | tail -8; echo "STEP assemble ${PIPESTATUS[0]}"
v=0.2.53; u=https://github.com/ardia-browser/ardia/releases/download/v$v
(cd "$T" && curl -fsSL --retry 3 -O "$u/Ardia-$v-windows-x64-setup.exe" && curl -fsSL --retry 3 -O "$u/Ardia-$v-windows-x64-setup.exe.sha256" && sha256sum -c "Ardia-$v-windows-x64-setup.exe.sha256") || exit 1
cat > "$T/copies.ps1" <<PS
\$ErrorActionPreference='Stop'
\$r = Start-Process "\$env:RUNNER_TEMP\\Ardia-$v-windows-x64-setup.exe" -ArgumentList '/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/CURRENTUSER','/NOICONS',"/DIR=\$env:RUNNER_TEMP\\ardia" -Wait -PassThru; "installer \$(\$r.ExitCode)"
. scripts/windows/gpui-layout.ps1
New-GpuiTestCopy "\$env:RUNNER_TEMP\\ardia" "\$env:RUNNER_TEMP\\old"
PS
powershell -NoProfile -ExecutionPolicy Bypass -File "$(cygpath -w "$T/copies.ps1")"; echo "STEP copies $?"
go() { side=$1; n=$2; shift 2; echo "PART $side $*"; env "$@" GIVE=40 timeout 1500 python lab/late4.py "$(cygpath -w "$T/$side")" "$(cygpath -w "$T/out")" "$n" 2>&1 | sed "s/^RESULT {/RESULT {\"side\": \"$side\", /"; }
go patched 2 WAYS=sign-out,quit WAITS=0.3
go patched 1 WAYS=sign-out SECOND=1 WAITS=0.3
for turn in 1 2 3 4; do for side in old patched; do go $side 1 WAYS=sign-out BUSY=1 LOAD=1 WAITS=0.3; done; done
for turn in 1 2; do for side in old patched; do go $side 1 WAYS=sign-out BUSY=1 LOAD=4 WAITS=0.3; done; done
exit 0
