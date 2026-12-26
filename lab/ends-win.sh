set -uo pipefail
out=$PWD/target/pair; mkdir -p "$out"; T=$(cygpath -u "$RUNNER_TEMP"); D=$(cygpath -u "$AGENT_DOWNLOADS"); v=0.2.53; u=https://github.com/ardia-browser/ardia/releases/download/v$v
(cd "$T" && curl -fsSL --retry 3 -O "$u/Ardia-$v-windows-x64-setup.exe" && curl -fsSL --retry 3 -O "$u/Ardia-$v-windows-x64-setup.exe.sha256" && sha256sum -c "Ardia-$v-windows-x64-setup.exe.sha256") & get=$!
tar -xzf "$(find "$D" -name artifact.tgz | head -1)" -C "$T"; main=$(find "$T" -name ardia_app_host.dll | head -1); echo "STEP main app $(sha256sum "$main" | cut -c1-12)"
wait $get || exit 1
mkdir -p "$T/zip" "$T/emain" "$T/enew"; (cd "$T/zip" && curl -fsSL --retry 3 -O https://github.com/ardia-browser/ardia/releases/download/windows-engine-5ebe22ced4b1/ardia-chromium-win-x64.zip && echo "e49518b7796cfb0f2b01cd49d5a8eaa5e6f099422c5a554be01e85950e669218  ardia-chromium-win-x64.zip" | sha256sum -c) || exit 1
(cd "$T/emain" && 7z x -y "$(cygpath -w "$T/zip/ardia-chromium-win-x64.zip")" > /dev/null); (cd "$T/enew" && 7z x -y "$(cygpath -w "$(find "$D" -name ardia-chromium-win-x64.zip | head -1)")" > /dev/null)
cat > "$T/copies.ps1" <<PS
\$ErrorActionPreference='Stop'
\$r = Start-Process "\$env:RUNNER_TEMP\\Ardia-$v-windows-x64-setup.exe" -ArgumentList '/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/CURRENTUSER','/NOICONS',"/DIR=\$env:RUNNER_TEMP\\ardia" -Wait -PassThru; "installer \$(\$r.ExitCode)"
. scripts/windows/gpui-layout.ps1
PS
powershell -NoProfile -ExecutionPolicy Bypass -File "$(cygpath -w "$T/copies.ps1")"; echo "STEP copies $?"
for side in emain enew; do e=$(dirname "$(find "$T/$side" -name chrome.dll | head -1)"); powershell -NoProfile -ExecutionPolicy Bypass -File scripts/windows/assemble-gpui.ps1 -Engine "$(cygpath -w "$e")" -AppDll "$(cygpath -w "$main")" -Out "$(cygpath -w "$T/app-$side")" -NoUboSeed -TestBuild -LauncherName Ardia.exe -Version 0.2.54 2>&1 | tail -2; echo "STEP assemble $side ${PIPESTATUS[0]}"
  mkdir -p "$T/app-$side/Resources"; rm -rf "$T/app-$side/Resources/Extensions"; cp -R "$T/ardia/Resources/Extensions" "$T/app-$side/Resources/Extensions"; echo "STEP $side app $(sha256sum "$T/app-$side/ArdiaApp.dll" | cut -c1-12) engine $(sha256sum "$T/app-$side/chrome.dll" | cut -c1-12) lists $(find "$T/app-$side/Resources/Extensions" -type f | wc -l)"; done
go() { SIDE=$1 WAY=$2 LOAD=$3 FROM=$4 PLACE=$5 timeout 300 python lab/gone4.py "$(cygpath -w "$T/app-$1")" "$(cygpath -w "$T/out-$1")" "${6:-1}" 2>&1 | grep -aE "^(RESULT|LEFT|WARM|Trace|[A-Za-z]*Error)"; }
for side in emain enew; do go $side quit 1 1 warm 0; done
for round in $(seq 1 "$ROUNDS"); do if [ $(((round + NUMBER) % 2)) = 0 ]; then s="emain enew"; else s="enew emain"; fi
  for way in as-is quit; do for side in $s; do go $side $way 1 $((round + 100 * NUMBER)) busy; done; done; done
for side in emain enew; do for way in as-is quit; do go $side $way 0 $((900 + NUMBER)) calm; done; done
exit 0
