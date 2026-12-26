set -uo pipefail
out=$PWD/target/closemac; rm -rf "$out"; mkdir -p "$out"; v=0.2.53
new=$(find "$AGENT_DOWNLOADS" -name "ArdiaCore-*.tar.xz" ! -name "*symbols*" ! -name "*source*" ! -name "*mac-x64*" | head -1); echo "STEP engine $(basename "$new")"; case "$new" in *"$WANT_KEY"*) ;; *) echo "STEP wrong engine"; ls -R "$AGENT_DOWNLOADS" | head -20; exit 1;; esac
(cd "$(dirname "$new")" && shasum -a 256 -c "$(basename "$new").sha256") || exit 1
o=ArdiaCore-$OLD_ENGINE.tar.xz; u=https://github.com/ardia-browser/ardia/releases/download/engine-$OLD_ENGINE; (cd "$RUNNER_TEMP" && curl -fsSL --retry 3 -O "$u/$o" && curl -fsSL --retry 3 -O "$u/$o.sha256" && shasum -a 256 -c "$o.sha256") || exit 1
mkdir -p "$RUNNER_TEMP/engine-new" "$RUNNER_TEMP/engine-old"; tar -xJf "$new" -C "$RUNNER_TEMP/engine-new"; tar -xJf "$RUNNER_TEMP/$o" -C "$RUNNER_TEMP/engine-old"
python3 -m venv "$RUNNER_TEMP/py" && "$RUNNER_TEMP/py/bin/pip" -q install pyobjc-framework-Quartz 2>&1 | tail -1; echo "STEP tools $?"; 
for p in $STAGES; do side=${p%%:*}; mkdir -p "$HOME/$side" "$RUNNER_TEMP/$side"; tar -xzf "$(find "$AGENT_DOWNLOADS" -path "*${p#*:}*" -name artifact.tgz | head -1)" -C "$RUNNER_TEMP/$side"; tar -xJf "$(find "$RUNNER_TEMP/$side" -name app.txz | head -1)" -C "$HOME/$side"; fw=$(find "$RUNNER_TEMP/engine-$side" -maxdepth 3 -name "Chromium Framework.framework" | head -1); cp -cR "$fw" "$HOME/$side/Ardia.app/Contents/Frameworks/" || exit 1; done
for side in $SIDES; do app=$(find "$HOME/$side" -maxdepth 2 -name '*.app' | head -1); xattr -cr "$app"; codesign --force --deep --sign - "$app" 2>&1 | tail -1
  echo "STEP $side $(shasum -a 256 "$app/Contents/MacOS/Ardia" 2>/dev/null | cut -c1-12) $(/usr/libexec/PlistBuddy -c 'Print CFBundleShortVersionString' "$app/Contents/Info.plist")"
  exe="$app/Contents/MacOS/$(/usr/libexec/PlistBuddy -c 'Print CFBundleExecutable' "$app/Contents/Info.plist")"
  [ $side = before ] && [ -n "${ONLY_AFTER:-}" ] && continue
  perl -e 'alarm 420; exec @ARGV' "$RUNNER_TEMP/py/bin/python" -B lab/close-ask.py "$exe" "$out" $side; echo "STEP $side done $?"; sleep 3; done
exit 0
