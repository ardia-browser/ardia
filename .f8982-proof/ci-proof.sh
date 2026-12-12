#!/bin/bash
set -u
root=$PWD
kit=$root/.f8982-proof
out=$kit/out
mkdir -p "$out"
swiftc -O "$kit/card.swift" -o "$kit/card" > "$out/card-build.log" 2>&1 || { cat "$out/card-build.log"; exit 1; }
build() {
  scripts/build-gpui-macos.sh --test-build --out "$RUNNER_TEMP/$1" > "$out/build-$1.log" 2>&1 || { tail -80 "$out/build-$1.log"; exit 1; }
  echo "built $1"
}
build after
cp "$kit/native_views.base.rs" third_party/gpui/gpui_macos/src/window/native_views.rs
build before
git checkout -- third_party/gpui/gpui_macos/src/window/native_views.rs
cd "$kit"
python3 -m http.server 8711 --bind 127.0.0.1 --directory "$kit" > /dev/null 2>&1 &
python3 -m http.server 8712 --bind 127.0.0.1 --directory "$kit" > /dev/null 2>&1 &
sleep 2
export FILM_ROOT="$out"
./film.sh fb "$RUNNER_TEMP/after/Ardia.app" "AFTER (fix): Chromium -> WebKit -> Chromium, then Space / K" 2>&1 | tee "$out/film-after.txt"
./film.sh fz "$RUNNER_TEMP/before/Ardia.app" "BEFORE (main): Chromium -> WebKit -> Chromium, then Space / K" 2>&1 | tee "$out/film-before.txt"
cp "$HOME"/f8d/*.log "$out/" 2>/dev/null
for pid in $(jobs -p); do kill "$pid"; done
grep -q "PAUSED 4" "$out/film-after.txt"
