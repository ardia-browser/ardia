set -uo pipefail
root=$PWD; out=$PWD/target/picker; mkdir -p "$out"; . scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
G=third_party/gpui/gpui_linux/src/linux
(cd "$RUNNER_TEMP" && u=https://github.com/ardia-browser/ardia/releases/download/engine-737a2020fc3a/ArdiaCore-737a2020fc3a-linux-x64.tar.xz && curl -fsSL --retry 3 -O "$u" && curl -fsSL --retry 3 -O "$u.sha256" && sha256sum -c ArdiaCore-737a2020fc3a-linux-x64.tar.xz.sha256 && mkdir -p engine && tar -xJf ArdiaCore-737a2020fc3a-linux-x64.tar.xz -C engine) & get=$!
build() { lib=$(CARGO_INCREMENTAL=0 scripts/linux/build-gpui.sh app-lib --cpu x64 --profile ci-package --native --target-dir "$root/target/lab" 2> "$out/build-$1.log" | tail -1); echo "STEP build $1 $? $lib"; [ -f "$lib" ] || { grep -aE -A9 "^error" "$out/build-$1.log" | head -40; exit 1; }; mkdir -p "$RUNNER_TEMP/$1"; cp "$lib" "$RUNNER_TEMP/$1/libardia_app_host.so"; sha256sum "$RUNNER_TEMP/$1/libardia_app_host.so" | cut -c1-12; }
build after
for f in x11 wayland; do python3 - $G/$f/window.rs <<'P'
import sys
p = sys.argv[1]; s = open(p).read(); a = "        self.0.pickers.any()\n"; assert s.count(a) == 1
open(p, "w").write(s.replace(a, "        self.0.pickers.any() && false\n"))
P
done
build before
wait $get || { echo "STEP no engine"; exit 1; }
bash scripts/linux/apt-install.sh libgtk-3-0t64 libnss3 libxss1 libasound2t64 libgbm1 xz-utils xvfb openbox xdotool x11-xkb-utils xkb-data imagemagick python3-gi dbus-x11 binutils > "$out/apt.log" 2>&1; echo "STEP tools $?"
sudo sysctl -qw kernel.apparmor_restrict_unprivileged_userns=0 || true
dir=$(dirname "$(find "$RUNNER_TEMP/engine" -name chrome -type f | head -1)")
for s in before after; do python3 scripts/linux/package.py --cpu x64 --out "$dir" --app-lib "$RUNNER_TEMP/$s/libardia_app_host.so" --version 0.2.54 --no-ubo-seed --allow-host-glibc --fast --stage-only "$HOME/$s" 2>&1 | tail -2; echo "STEP stage $s ${PIPESTATUS[0]}"; done
Xvfb :77 -screen 0 1100x760x24 >/dev/null 2>&1 & sleep 2; export DISPLAY=:77; openbox >/dev/null 2>&1 & sleep 1
for s in before after before after; do timeout 200 dbus-run-session -- python3 lab/picker.py "$(find "$HOME/$s" -path '*bin/ardia' | head -1)" "$out" $s; echo "STEP ran $s $?"; sleep 2; done
exit 0
