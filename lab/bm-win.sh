set -uo pipefail
out=$PWD/target/bm-win; mkdir -p "$out"; T=$(cygpath -u "$RUNNER_TEMP"); D=$(cygpath -u "$AGENT_DOWNLOADS"); dll=target/x86_64-pc-windows-msvc/ci-package/ardia_app_host.dll
old=$(find "$D" -name artifact.tgz 2>/dev/null | head -1)
if [ -n "$old" ]; then mkdir -p "$(dirname "$dll")"; tar -xzf "$old" -C "$T"; cp "$(find "$T" -name ardia_app_host.dll | head -1)" "$dll"; echo "STEP reuse $?"
else CARGO_INCREMENTAL=0 cargo build --locked --profile ci-package -p ardia-app-host --target x86_64-pc-windows-msvc > "$out/build.log" 2>&1; b=$?; echo "STEP build $b"; [ $b = 0 ] || { grep -A12 "^error" "$out/build.log" | head -40; exit 1; }; cp "$dll" "$out/"; fi
z=$(find "$D" -name 'ardia-chromium-win-x64.zip' | head -1); echo "engine $z"; mkdir -p "$T/engine"; (cd "$T/engine" && 7z x -y "$(cygpath -w "$z")" > /dev/null); echo "STEP unzip $?"; e=$(dirname "$(find "$T/engine" -name chrome.dll | head -1)"); echo "dir $e"
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/windows/assemble-gpui.ps1 -Engine "$(cygpath -w "$e")" -AppDll "$(cygpath -w "$PWD/$dll")" -Out "$(cygpath -w "$T/patched")" -NoUboSeed -TestBuild -LauncherName Ardia.exe -Version 0.2.54 2>&1 | tail -8; echo "STEP assemble ${PIPESTATUS[0]}"
export APP="$(cygpath -w "$T/patched")"; N=2
run() { echo "PART $*"; env "$@" timeout 2400 python lab/late4.py "$APP" "$(cygpath -w "$T/out")" "$N" 2>&1; }
run WAYS=sign-out,quit WAITS=0.3,6
N=4; run WAYS=sign-out BUSY=1 WAITS=0.3
N=2; run WAYS=sign-out SECOND=1 WAITS=0.3
exit 0
