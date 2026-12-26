set -uo pipefail
out=$PWD/target/bm-win; mkdir -p "$out"; T=$(cygpath -u "$RUNNER_TEMP"); D=$(cygpath -u "$AGENT_DOWNLOADS"); dll=target/x86_64-pc-windows-msvc/ci-package/ardia_app_host.dll
old=$(find "$D" -name artifact.tgz 2>/dev/null | head -1)
if [ -n "$old" ]; then mkdir -p "$(dirname "$dll")"; tar -xzf "$old" -C "$T"; cp "$(find "$T" -name ardia_app_host.dll | head -1)" "$dll"; echo "STEP reuse $?"
else CARGO_INCREMENTAL=0 cargo build --locked --profile ci-package -p ardia-app-host --target x86_64-pc-windows-msvc > "$out/build.log" 2>&1; b=$?; echo "STEP build $b"; [ $b = 0 ] || { grep -A12 "^error" "$out/build.log" | head -40; exit 1; }; cp "$dll" "$out/"; fi
z=$(find "$D" -name 'ardia-chromium-win-x64.zip' | head -1); echo "engine $z"; mkdir -p "$T/engine"; (cd "$T/engine" && 7z x -y "$(cygpath -w "$z")" > /dev/null); echo "STEP unzip $?"; e=$(dirname "$(find "$T/engine" -name chrome.dll | head -1)"); echo "dir $e"
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/windows/assemble-gpui.ps1 -Engine "$(cygpath -w "$e")" -AppDll "$(cygpath -w "$PWD/$dll")" -Out "$(cygpath -w "$T/patched")" -NoUboSeed -TestBuild -LauncherName Ardia.exe -Version 0.2.54 2>&1 | tail -8; echo "STEP assemble ${PIPESTATUS[0]}"
me=$(cygpath -u "$AGENT_DOWNLOADS"); mkdir -p "$T/mainzip" "$T/mainengine"; (cd "$T/mainzip" && curl -fsSL --retry 3 -O https://github.com/ardia-browser/ardia/releases/download/windows-engine-f63ad94ca1f3/ardia-chromium-win-x64.zip && echo "f095f7f72304ee41ffab366d133092f1fbb91c9d00b27bef5b7a934cfd0daf06  ardia-chromium-win-x64.zip" | sha256sum -c) || exit 1
(cd "$T/mainengine" && 7z x -y "$(cygpath -w "$T/mainzip/ardia-chromium-win-x64.zip")" > /dev/null); m=$(dirname "$(find "$T/mainengine" -name chrome.dll | head -1)")
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/windows/assemble-gpui.ps1 -Engine "$(cygpath -w "$m")" -AppDll "$(cygpath -w "$PWD/$dll")" -Out "$(cygpath -w "$T/main")" -NoUboSeed -TestBuild -LauncherName Ardia.exe -Version 0.2.54 2>&1 | tail -4; echo "STEP assemble main ${PIPESTATUS[0]}"
v=0.2.53; u=https://github.com/ardia-browser/ardia/releases/download/v$v
(cd "$T" && curl -fsSL --retry 3 -O "$u/Ardia-$v-windows-x64-setup.exe" && curl -fsSL --retry 3 -O "$u/Ardia-$v-windows-x64-setup.exe.sha256" && sha256sum -c "Ardia-$v-windows-x64-setup.exe.sha256") || exit 1
cat > "$T/copies.ps1" <<PS
\$ErrorActionPreference='Stop'
\$r = Start-Process "\$env:RUNNER_TEMP\\Ardia-$v-windows-x64-setup.exe" -ArgumentList '/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/CURRENTUSER','/NOICONS',"/DIR=\$env:RUNNER_TEMP\\ardia" -Wait -PassThru; "installer \$(\$r.ExitCode)"
. scripts/windows/gpui-layout.ps1
New-GpuiTestCopy "\$env:RUNNER_TEMP\\ardia" "\$env:RUNNER_TEMP\\old"
New-GpuiTestCopy "\$env:RUNNER_TEMP\\ardia" "\$env:RUNNER_TEMP\\oldnewapp"
Remove-Item "\$env:RUNNER_TEMP\\oldnewapp\\ArdiaApp.dll"
Copy-Item 'target\\x86_64-pc-windows-msvc\\ci-package\\ardia_app_host.dll' "\$env:RUNNER_TEMP\\oldnewapp\\ArdiaApp.dll"
PS
powershell -NoProfile -ExecutionPolicy Bypass -File "$(cygpath -w "$T/copies.ps1")"; echo "STEP copies $?"
for side in main patched; do mkdir -p "$T/$side/Resources"; rm -rf "$T/$side/Resources/Extensions"; cp -R "$T/ardia/Resources/Extensions" "$T/$side/Resources/Extensions"; done
for side in old oldnewapp main patched; do echo "STEP lists $side $(cd "$T/$side/Resources/Extensions" && find . -type f | sort | xargs -d '\n' sha256sum | sha256sum | cut -c1-12) $(find "$T/$side/Resources/Extensions" -type f | wc -l)"; done
go() { SIDE=$1 LOAD=$2 timeout 500 python lab/late6.py "$(cygpath -w "$T/$1")" "$(cygpath -w "$T/out-$1")" "$3" 2>&1; }
for side in old oldnewapp main patched; do go $side 1 0; done
for turn in 1 2 3 4 5 6; do for side in old oldnewapp main patched; do go $side 1 1; done; done
for side in old main; do go $side 0 1; done
exit 0
