set -uo pipefail
curl -fsSL --retry 3 -o "$RUNNER_TEMP/a.zip" https://github.com/ardia-browser/ardia/releases/download/v0.2.53/Ardia-0.2.53.zip || exit 1
mkdir -p "$HOME/t" "$RUNNER_TEMP/page"; ditto -xk "$RUNNER_TEMP/a.zip" "$HOME/t"; app=$(find "$HOME/t" -maxdepth 2 -name '*.app' | head -1); xattr -cr "$app"; codesign --force --deep --sign - "$app" 2>&1 | tail -1
for p in a b c d e; do echo "<title>page $p</title>" > "$RUNNER_TEMP/page/$p.html"; done
python3 -I -m http.server 8791 --bind 127.0.0.1 --directory "$RUNNER_TEMP/page" >/dev/null 2>&1 &
perl -e 'alarm 1200; exec @ARGV' python3 -I lab/hup.py "$app/Contents/MacOS/Ardia" mac-0.2.53 2
exit 0
