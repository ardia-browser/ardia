set -uo pipefail
find "$AGENT_DOWNLOADS" -type f | head; tar -xzf "$(find "$AGENT_DOWNLOADS" -name artifact.tgz | head -1)" -C "$RUNNER_TEMP" || exit 1
mkdir -p "$HOME/t" "$RUNNER_TEMP/engine"; tar -C "$HOME/t" -xJf "$(find "$RUNNER_TEMP" -name app.txz | head -1)"; app=$HOME/t/Ardia.app
e=$(find "$AGENT_DOWNLOADS" -path '*mac*' \( -name '*.tar.xz' -o -name '*.zip' \) ! -name '*symbols*' ! -name '*source*' | head -1); echo "engine $e"; case "$e" in *.zip) ditto -xk "$e" "$RUNNER_TEMP/engine";; *) tar -xJf "$e" -C "$RUNNER_TEMP/engine";; esac
f=$(find "$RUNNER_TEMP/engine" -maxdepth 4 -name 'Chromium Framework.framework' | head -1); echo "framework $f"; mkdir -p "$app/Contents/Frameworks"; rm -rf "$app/Contents/Frameworks/Chromium Framework.framework"; ditto "$f" "$app/Contents/Frameworks/Chromium Framework.framework"
xattr -cr "$app"; codesign --force --deep --sign - "$app" 2>&1 | tail -1; codesign --verify --deep "$app"; echo "STEP signed $?"
export APP="$app/Contents/MacOS/ardia" PY="python3 -I"; T=1
run() { echo "PART $*"; env "$@" perl -e 'alarm 2000; exec @ARGV' $PY lab/late4.py "$APP" "$RUNNER_TEMP/out" "$T" 2>&1; }
run WAYS=term-main WAITS=0.3
T=4; run WAYS=term-main BUSY=1 WAITS=0.3
T=4; run WAYS=term-all BUSY=1 WAITS=0.3
T=5; run WAYS=term-main WAITS=0.3
T=4; run WAYS=term-main SETTLE=0.5 WAITS=0.3
T=2; run WAYS=term-all,hup-main,logout-event,quit WAITS=0.3,6
T=2; run WAYS=term-main SECOND=1 WAITS=0.3
exit 0
