set -euo pipefail
O="$PWD/target/f6-rules"; mkdir -p "$O/out"
F="Contents/Frameworks/Chromium Framework.framework"
W=$(mktemp -d); tar -xzf "$AGENT_DOWNLOADS/51778169138/agent-check-f6-1798198230-29801/artifact.tgz" -C "$W"
mkdir "$W/engine"; ditto -x -k "$(find "$W" -name after.zip | head -1)" "$W/engine"
E="$(ls -d "$W"/engine/*.app)/$F"; ls -d "$E"
bad=0
GPUI_CHECKS_HERE=1 scripts/gpui-checks.sh --crates ardia-webkit,ardia-app clippy > "$W/clippy.log" 2>&1 && echo "lint clean" || { grep -A12 "^error" "$W/clippy.log" | head -60; bad=1; }
cargo test --locked -p ardia-webkit --lib content_rules 2>&1 | tail -4 || bad=1
cargo test --locked -p ardia-app --test macos_harnesses -- webkit_native > "$W/native.log" 2>&1 || bad=1
grep -E "helper|^FAIL|[0-9]+ passed|not ok|^error" "$W/native.log" | tail -20
scripts/build-gpui-macos.sh --release --framework "$E" --out "$O/after" 2>&1 | tail -3
ditto -c -k --keepParent "$(ls -d "$O"/after/*.app)" "$O/out/after2.zip"
ls -l "$O/out"; echo "bad $bad"; exit $bad
