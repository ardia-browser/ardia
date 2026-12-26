#!/usr/bin/env bash
set -euo pipefail
O=$PWD/$1; shift; mkdir -p "$O"; T=$(cygpath -u "$RUNNER_TEMP")
D=$(cygpath -u "$AGENT_DOWNLOADS"); find "$D" -type f -size +0 -printf '%s %p\n'
choco install -y ffmpeg --no-progress --limit-output >"$T/choco.log" 2>&1 & F=$!
command -v zstd >/dev/null || choco install -y zstandard --no-progress --limit-output >/dev/null
export PATH="$PATH:/c/ProgramData/chocolatey/bin"
AE="$D/$ENGINE_RUN/engine-dev-win-x64"; AB="$D/$WIN_BINS_RUN/windows-x64-bins"; BB="$D/$WIN_BINS_RUN/windows-x64-bins"
Z=$(find "$AE" -name '*.zip' ! -name '*symbols*' ! -name '*pdb*' | head -1); echo "after engine $Z"; sha256sum "$Z"; find "$AE" -name '*.sha256' -exec cat {} +
unpack(){ mkdir -p "$T/eng-$1" "$T/bins-$1"; /c/Windows/System32/tar.exe -xf "$(cygpath -w "$2")" -C "$(cygpath -w "$T/eng-$1")"; zstd -dqf "$3/ardia_app_host.dll.zst" -o "$T/bins-$1/ardia_app_host.dll"
  E=$(dirname "$(find "$T/eng-$1" -name chrome.exe | head -1)"); pwsh -NoProfile -File scripts/windows/assemble-gpui.ps1 -Engine "$(cygpath -w "$E")" -AppDll "$(cygpath -w "$T/bins-$1/ardia_app_host.dll")" -LauncherName Ardia.exe -TestBuild -Out "$(cygpath -w "$T/app-$1")" | tail -2; }
unpack after "$Z" "$AB"; wait $F || tail -5 "$T/choco.log"
powershell -NoProfile -Command 'Set-DisplayResolution -Width 1920 -Height 1080 -Force' || true
python uh-win/page.py & P=$!; sleep 1
python uh-win/scale.py "${1##*-}" | tee "$O/scale.txt"
for run in "$@"; do echo "=== $run"; timeout 1150 python -u uh-win/drive.py "$run" "$(cygpath -w "$T/app-${run%%-*}")" "$(cygpath -w "$O")" 2>&1 | tee "$O/$run.txt" || echo "driver ended $?"; done
kill $P || true; ls -la "$O"
