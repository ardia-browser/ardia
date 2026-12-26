set -uo pipefail
out=$PWD/target/closemac; rm -rf "$out"; mkdir -p "$out"; v=0.2.53
e=https://github.com/ardia-browser/ardia/releases/download/engine-$ENGINE/ArdiaCore-$ENGINE.tar.xz
(cd "$RUNNER_TEMP" && curl -fsSL --retry 3 -O "$e" && curl -fsSL --retry 3 -O "$e.sha256" && shasum -a 256 -c "ArdiaCore-$ENGINE.tar.xz.sha256" && mkdir -p engine && tar -xJf "ArdiaCore-$ENGINE.tar.xz" -C engine) & eng=$!
python3 -m venv "$RUNNER_TEMP/py" && "$RUNNER_TEMP/py/bin/pip" -q install pyobjc-framework-Quartz 2>&1 | tail -1; echo "STEP tools $?"; wait $eng || { echo "STEP no engine"; exit 1; }
for p in $STAGES; do side=${p%%:*}; mkdir -p "$HOME/$side" "$RUNNER_TEMP/$side"; tar -xzf "$(find "$AGENT_DOWNLOADS" -path "*${p#*:}*" -name artifact.tgz | head -1)" -C "$RUNNER_TEMP/$side"; tar -xJf "$(find "$RUNNER_TEMP/$side" -name app.txz | head -1)" -C "$HOME/$side"; fw=$(find "$RUNNER_TEMP/engine" -maxdepth 3 -name "Chromium Framework.framework" | head -1); cp -cR "$fw" "$HOME/$side/Ardia.app/Contents/Frameworks/" || exit 1; done
for side in $SIDES; do app=$(find "$HOME/$side" -maxdepth 2 -name '*.app' | head -1); xattr -cr "$app"; codesign --force --deep --sign - "$app" 2>&1 | tail -1
  echo "STEP $side $(shasum -a 256 "$app/Contents/MacOS/Ardia" 2>/dev/null | cut -c1-12) $(/usr/libexec/PlistBuddy -c 'Print CFBundleShortVersionString' "$app/Contents/Info.plist")"
  exe="$app/Contents/MacOS/$(/usr/libexec/PlistBuddy -c 'Print CFBundleExecutable' "$app/Contents/Info.plist")"
  [ $side = before ] && [ -n "${ONLY_AFTER:-}" ] && continue
  perl -e 'alarm 420; exec @ARGV' "$RUNNER_TEMP/py/bin/python" -B lab/close-ask.py "$exe" "$out" $side; echo "STEP $side done $?"; sleep 3; done
exit 0
