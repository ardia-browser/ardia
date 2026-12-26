set -uo pipefail
out=$PWD/target/pair; mkdir -p "$out"; T=$(cygpath -u "$RUNNER_TEMP"); D=$(cygpath -u "$AGENT_DOWNLOADS"); v=0.2.53; u=https://github.com/ardia-browser/ardia/releases/download/v$v
(cd "$T" && curl -fsSL --retry 3 -O "$u/Ardia-$v-windows-x64-setup.exe" && curl -fsSL --retry 3 -O "$u/Ardia-$v-windows-x64-setup.exe.sha256" && sha256sum -c "Ardia-$v-windows-x64-setup.exe.sha256") & get=$!
tar -xzf "$(find "$D" -name artifact.tgz | head -1)" -C "$T"; main=$(find "$T" -name ardia_app_host.dll | head -1); echo "STEP main app $(sha256sum "$main" | cut -c1-12)"
wait $get || exit 1
mkdir -p "$T/zip" "$T/emain" "$T/enew"; (cd "$T/zip" && curl -fsSL --retry 3 -O https://github.com/ardia-browser/ardia/releases/download/windows-engine-f63ad94ca1f3/ardia-chromium-win-x64.zip && echo "f095f7f72304ee41ffab366d133092f1fbb91c9d00b27bef5b7a934cfd0daf06  ardia-chromium-win-x64.zip" | sha256sum -c) || exit 1
(cd "$T/emain" && 7z x -y "$(cygpath -w "$T/zip/ardia-chromium-win-x64.zip")" > /dev/null); (cd "$T/enew" && 7z x -y "$(cygpath -w "$(find "$D" -name ardia-chromium-win-x64.zip | head -1)")" > /dev/null)
cat > "$T/copies.ps1" <<PS
\$ErrorActionPreference='Stop'
\$r = Start-Process "\$env:RUNNER_TEMP\\Ardia-$v-windows-x64-setup.exe" -ArgumentList '/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/CURRENTUSER','/NOICONS',"/DIR=\$env:RUNNER_TEMP\\ardia" -Wait -PassThru; "installer \$(\$r.ExitCode)"
. scripts/windows/gpui-layout.ps1
PS
powershell -NoProfile -ExecutionPolicy Bypass -File "$(cygpath -w "$T/copies.ps1")"; echo "STEP copies $?"
for side in emain enew; do e=$(dirname "$(find "$T/$side" -name chrome.dll | head -1)"); powershell -NoProfile -ExecutionPolicy Bypass -File scripts/windows/assemble-gpui.ps1 -Engine "$(cygpath -w "$e")" -AppDll "$(cygpath -w "$main")" -Out "$(cygpath -w "$T/app-$side")" -NoUboSeed -TestBuild -LauncherName Ardia.exe -Version 0.2.54 2>&1 | tail -2; echo "STEP assemble $side ${PIPESTATUS[0]}"
  mkdir -p "$T/app-$side/Resources"; rm -rf "$T/app-$side/Resources/Extensions"; cp -R "$T/ardia/Resources/Extensions" "$T/app-$side/Resources/Extensions"; echo "STEP $side app $(sha256sum "$T/app-$side/ArdiaApp.dll" | cut -c1-12) engine $(sha256sum "$T/app-$side/chrome.dll" | cut -c1-12) lists $(find "$T/app-$side/Resources/Extensions" -type f | wc -l)"; done
go() { SIDE=$1 LOAD=$2 FROM=$4 PLACE=$5 timeout 500 python lab/late7.py "$(cygpath -w "$T/app-$1")" "$(cygpath -w "$T/out-$1")" "$3" 2>&1 | grep -aE "^(RESULT|WARM|WARMQUIT)|WARN"; }
order() { if [ $((($1 + NUMBER) % 2)) = 0 ]; then echo emain enew; else echo enew emain; fi; }
for side in $(order 0); do go $side 1 0 1 warm; done
for round in 0 1 2 3 4 5; do place=0; for side in $(order $round); do place=$((place + 1)); go $side 1 1 $((round + 1)) $place; done; done
for round in 6 7; do for side in $(order $round); do go $side 0 1 $((round + 1)) calm; done; done
exit 0
