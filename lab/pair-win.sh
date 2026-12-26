set -uo pipefail
out=$PWD/target/keys; mkdir -p "$out"; T=$(cygpath -u "$RUNNER_TEMP"); D=$(cygpath -u "$AGENT_DOWNLOADS"); v=0.2.53; u=https://github.com/ardia-browser/ardia/releases/download
(cd "$T" && curl -fsSL --retry 3 -O "$u/v$v/Ardia-$v-windows-x64-setup.exe" && curl -fsSL --retry 3 -O "$u/v$v/Ardia-$v-windows-x64-setup.exe.sha256" && sha256sum -c "Ardia-$v-windows-x64-setup.exe.sha256") & a=$!
mkdir -p "$T/zip" "$T/emain" "$T/enew"; (cd "$T/zip" && curl -fsSL --retry 3 -O "$u/windows-engine-42cbe15e813a/ardia-chromium-win-x64.zip" && echo "6881cc769ddf0c1e82148c8968fbdfc336e7a3d66ae3830c620a1379ebfa8b61  ardia-chromium-win-x64.zip" | sha256sum -c) & b=$!
(command -v ffmpeg > /dev/null || choco install -y ffmpeg --no-progress --limit-output > "$out/choco.log" 2>&1; python -m pip -q install pillow 2>&1 | tail -1) & c=$!
wait $a || exit 1; wait $b || exit 1; wait $c; export PATH="$PATH:/c/ProgramData/chocolatey/bin"; echo "STEP tools $? $(command -v ffmpeg) node $(node --version)"
for r in "$OLD_APP" "$NEW_APP"; do mkdir -p "$T/apps/$r"; tar -xzf "$(find "$D" -path "*$r*" -name artifact.tgz | head -1)" -C "$T/apps/$r" || exit 1; done; oldapp=$(find "$T/apps/$OLD_APP" -name ardia_app_host.dll | head -1); newapp=$(find "$T/apps/$NEW_APP" -name ardia_app_host.dll | head -1); key=$(find "$D" -name 'engine-key*' -type f | head -1); echo "STEP engine key $(head -c 12 "$key")"
[ "$(head -c 12 "$key")" = "$WANT_KEY" ] || { echo "STEP wrong engine"; exit 1; }
(cd "$T/emain" && 7z x -y "$(cygpath -w "$T/zip/ardia-chromium-win-x64.zip")" > /dev/null) & (cd "$T/enew" && 7z x -y "$(cygpath -w "$(find "$D" -name ardia-chromium-win-x64.zip | head -1)")" > /dev/null) & wait
cat > "$T/setup.ps1" <<PS
\$r = Start-Process "\$env:RUNNER_TEMP\\Ardia-$v-windows-x64-setup.exe" -ArgumentList '/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/CURRENTUSER','/NOICONS',"/DIR=\$env:RUNNER_TEMP\\ardia" -Wait -PassThru; "installer \$(\$r.ExitCode)"
(New-Object -ComObject Shell.Application).MinimizeAll()
PS
powershell -NoProfile -ExecutionPolicy Bypass -File "$(cygpath -w "$T/setup.ps1")"
for side in emain enew; do app=$oldapp; [ $side = enew ] && app=$newapp; e=$(dirname "$(find "$T/$side" -name chrome.dll | head -1)"); powershell -NoProfile -ExecutionPolicy Bypass -File scripts/windows/assemble-gpui.ps1 -Engine "$(cygpath -w "$e")" -AppDll "$(cygpath -w "$app")" -Out "$(cygpath -w "$T/app-$side")" -NoUboSeed -TestBuild -LauncherName Ardia.exe -Version 0.2.54 2>&1 | tail -2; echo "STEP assemble $side ${PIPESTATUS[0]}"
  mkdir -p "$T/app-$side/Resources"; rm -rf "$T/app-$side/Resources/Extensions"; cp -R "$T/ardia/Resources/Extensions" "$T/app-$side/Resources/Extensions"; echo "STEP $side app $(sha256sum "$T/app-$side/ArdiaApp.dll" | cut -c1-12) engine $(sha256sum "$T/app-$side/chrome.dll" | cut -c1-12)"; done
go() { timeout 300 python "lab/$1" "$(cygpath -w "$T/app-$2")" "$(cygpath -w "$out")" "$3"; echo "STEP ran $3 $?"; taskkill //F //IM Ardia.exe //T > /dev/null 2>&1; sleep 3; }
go bar-keys.py emain before; go bar-keys.py enew after
for k in ctrl+shift+period ctrl+shift+9; do TRIES=0 FILM=recording RECKEY=$k go keys.py enew "record-${k##*+}"; done
exit 0
