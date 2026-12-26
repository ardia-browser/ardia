set -u
sw_vers -productVersion; W=$(mktemp -d); mkdir "$W/packed" "$W/after" "$W/before"
for one in "$AGENT_DOWNLOADS"/*/agent-check-*/artifact.tgz; do tar -xzf "$one" -C "$W/packed"; done
Z() { find "$W/packed" -name "$1" | head -1; }
ditto -x -k "$(Z after2.zip)" "$W/after"; ditto -x -k "$(Z before-without-engine.zip)" "$W/before"
A=$(ls -d "$W"/after/*.app); B=$(ls -d "$W"/before/*.app); F="Contents/Frameworks/Chromium Framework.framework"
[ -d "$B/$F" ] || ditto "$A/$F" "$B/$F"
for one in "$A" "$B"; do codesign --force --sign - --entitlements crates/ardia-app/resources/Ardia.entitlements "$one" 2>&1 | tail -1; done
clang++ -std=c++20 -fobjc-arc -O1 -dynamiclib -o "$W/stall.dylib" tools/f6/stall.mm -framework AppKit -framework WebKit || exit 1
for turn in 1 2 3; do
  echo "== before, turn $turn"; node tools/f6/stall.mjs "$B" "$W/stall.dylib" 2>&1
  echo "== after, turn $turn"; node tools/f6/stall.mjs "$A" "$W/stall.dylib" 2>&1
done
echo "== after, helper killed"; node tools/f6/stall.mjs "$A" "$W/stall.dylib" kill 2>&1
exit 0
