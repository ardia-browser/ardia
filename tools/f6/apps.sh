set -euo pipefail
O="$PWD/target/f6-rules"; mkdir -p "$O/out"
F="Contents/Frameworks/Chromium Framework.framework"
W=$(mktemp -d); tar -xzf "$AGENT_DOWNLOADS/51778169138/agent-check-f6-1798198230-29801/artifact.tgz" -C "$W"
mkdir "$W/engine"; ditto -x -k "$(find "$W" -name after.zip | head -1)" "$W/engine"
E="$(ls -d "$W"/engine/*.app)/$F"; ls -d "$E"
AFTER=$(git rev-parse HEAD)
scripts/build-gpui-macos.sh --release --framework "$E" --out "$O/after" 2>&1 | tail -6
git fetch -q --depth 1 origin 20299618a9c424157e8d35e155ef5c369f7b0549
git checkout -q --detach FETCH_HEAD
scripts/build-gpui-macos.sh --release --framework "$E" --out "$O/before" 2>&1 | tail -6
git checkout -q --detach "$AFTER"
A=$(ls -d "$O"/after/*.app); B=$(ls -d "$O"/before/*.app)
diff -rq "$A/$F" "$B/$F" && echo "same engine in both"
diff -rq "$A/Contents/Resources/ContentRules" "$B/Contents/Resources/ContentRules" && echo "same rules in both"
ls -la "$A/Contents/Resources/ContentRules" | tail -20
rm -r "$B/$F"
ditto -c -k --keepParent "$A" "$O/out/after.zip"
ditto -c -k --keepParent "$B" "$O/out/before-without-engine.zip"
ls -l "$O/out"
