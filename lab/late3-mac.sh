set -uo pipefail
curl -fsSL --retry 3 -o "$RUNNER_TEMP/a.zip" https://github.com/ardia-browser/ardia/releases/download/v0.2.53/Ardia-0.2.53.zip || exit 1
mkdir -p "$HOME/t" "$RUNNER_TEMP/page"; ditto -xk "$RUNNER_TEMP/a.zip" "$HOME/t"; app=$(find "$HOME/t" -maxdepth 2 -name '*.app' | head -1); xattr -cr "$app"; codesign --force --deep --sign - "$app" 2>&1 | tail -1
export WAITS=0.3; perl -e 'alarm 2400; exec @ARGV' python3 -I lab/late3.py "$app/Contents/MacOS/Ardia" "$RUNNER_TEMP/out" 3
exit 0
