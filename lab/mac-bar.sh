set -uo pipefail
out=$PWD/target/mac-bar; mkdir -p "$out"; v=0.2.53
curl -fsSL --retry 3 -o "$RUNNER_TEMP/a.zip" "https://github.com/ardia-browser/ardia/releases/download/v$v/Ardia-$v.zip" & get=$!
python3 -m venv "$RUNNER_TEMP/py" && "$RUNNER_TEMP/py/bin/pip" -q install pyobjc-framework-Quartz pyobjc-framework-Cocoa 2>&1 | tail -1; echo "STEP tools $?"
wait $get || exit 1; mkdir -p "$HOME/t"; ditto -xk "$RUNNER_TEMP/a.zip" "$HOME/t"; app=$(find "$HOME/t" -maxdepth 2 -name '*.app' | head -1)
xattr -cr "$app"; codesign --force --deep --sign - "$app" 2>&1 | tail -1
perl -e 'alarm 300; exec @ARGV' "$RUNNER_TEMP/py/bin/python" lab/mac-bar.py "$app/Contents/MacOS/Ardia" "$out" mac; echo "STEP keys $?"; pkill -f "$app"
grep -aiE "extension|error" "$out/mac.log" | head -8
exit 0
