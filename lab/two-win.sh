set -uo pipefail
T=$(cygpath -u "$RUNNER_TEMP"); D=$(cygpath -u "$AGENT_DOWNLOADS"); v=0.2.53; u=https://github.com/ardia-browser/ardia/releases/download/v$v
(cd "$T" && curl -fsSL --retry 3 -O "$u/Ardia-$v-windows-x64-setup.exe" && curl -fsSL --retry 3 -O "$u/Ardia-$v-windows-x64-setup.exe.sha256" && sha256sum -c "Ardia-$v-windows-x64-setup.exe.sha256") & get=$!
mkdir -p "$T/a"; tar -xzf "$(find "$D" -name artifact.tgz | head -1)" -C "$T/a"; base=$(find "$T/a" -path "*/base/ardia_app_host.dll"); fixed=$(find "$T/a" -path "*/fixed/ardia_app_host.dll"); [ -s "$base" ] && [ -s "$fixed" ] || { echo "STEP no app"; exit 1; }
mkdir -p "$T/zip" "$T/emain"; (cd "$T/zip" && curl -fsSL --retry 3 -O https://github.com/ardia-browser/ardia/releases/download/windows-engine-f63ad94ca1f3/ardia-chromium-win-x64.zip && echo "f095f7f72304ee41ffab366d133092f1fbb91c9d00b27bef5b7a934cfd0daf06  ardia-chromium-win-x64.zip" | sha256sum -c) || exit 1
(cd "$T/emain" && 7z x -y "$(cygpath -w "$T/zip/ardia-chromium-win-x64.zip")" > /dev/null); wait $get || exit 1
cat > "$T/copies.ps1" <<PS
\$ErrorActionPreference='Stop'
\$r = Start-Process "\$env:RUNNER_TEMP\\Ardia-$v-windows-x64-setup.exe" -ArgumentList '/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/CURRENTUSER','/NOICONS',"/DIR=\$env:RUNNER_TEMP\\ardia" -Wait -PassThru; "installer \$(\$r.ExitCode)"
. scripts/windows/gpui-layout.ps1
PS
powershell -NoProfile -ExecutionPolicy Bypass -File "$(cygpath -w "$T/copies.ps1")" | tail -1; echo "STEP copies ${PIPESTATUS[0]}"
e=$(dirname "$(find "$T/emain" -name chrome.dll | head -1)")
for side in base fixed; do powershell -NoProfile -ExecutionPolicy Bypass -File scripts/windows/assemble-gpui.ps1 -Engine "$(cygpath -w "$e")" -AppDll "$(cygpath -w "${!side}")" -Out "$(cygpath -w "$T/$side")" -NoUboSeed -TestBuild -LauncherName Ardia.exe -Version 0.2.54 2>&1 | tail -1; echo "STEP assemble $side ${PIPESTATUS[0]}"
  mkdir -p "$T/$side/Resources"; rm -rf "$T/$side/Resources/Extensions"; cp -R "$T/ardia/Resources/Extensions" "$T/$side/Resources/Extensions"; done
sides=(base fixed)
for side in "${sides[@]}"; do echo "STEP $side app $(sha256sum "$T/$side/ArdiaApp.dll" | cut -c1-12) engine $(sha256sum "$T/$side/chrome.dll" | cut -c1-12) lists $(find "$T/$side/Resources/Extensions" -type f | wc -l)"; done
go() { SIDE=$1 LOAD=$2 FROM=$4 PLACE=$5 timeout 500 python lab/late7.py "$(cygpath -w "$T/$1")" "$(cygpath -w "$T/out-$1")" "$3" 2>&1 | grep -aE "^(RESULT|STEPS|WARM|WARMQUIT)|WARN"; }
order() { if [ $((($1 + NUMBER) % 2)) = 0 ]; then echo base fixed; else echo fixed base; fi; }
for side in $(order 0); do go $side 1 0 1 warm; done
for round in $(seq 0 $((ROUNDS - 1))); do place=0; for side in $(order "$round"); do place=$((place + 1)); go $side 1 1 $((round + 1)) $place; done; done
exit 0
