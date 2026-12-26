set -uo pipefail
out=$PWD/target/keys; mkdir -p "$out"
for r in "$NEW_APP"; do mkdir -p "$RUNNER_TEMP/apps/$r"; tar -xzf "$(find "$AGENT_DOWNLOADS" -path "*$r*" -name artifact.tgz | head -1)" -C "$RUNNER_TEMP/apps/$r" || exit 1; done
pick() { lib=$RUNNER_TEMP/libardia_app_host.so; xz -dc "$(find "$RUNNER_TEMP/apps/$1" -name app.so.xz | head -1)" > "$lib"; chmod 755 "$lib"; echo "STEP app $1 $(sha256sum "$lib" | cut -c1-12)"; }
bash scripts/linux/apt-install.sh libgtk-3-0t64 libnss3 libxss1 libasound2t64 libgbm1 xz-utils xvfb openbox xdotool x11-xkb-utils xkb-data imagemagick python3-pil ffmpeg dbus-x11 binutils > "$out/apt.log" 2>&1; echo "STEP tools $? node $(node --version)"
engine() { e=$(find "$AGENT_DOWNLOADS" -name "ArdiaCore-$1*linux-x64.tar.xz" ! -name '*symbols*' ! -name '*source*' | head -1); [ -n "$e" ] || { echo "STEP no engine $1"; exit 1; }; (cd "$(dirname "$e")" && sha256sum -c "$(basename "$e").sha256") || exit 1; echo "STEP engine $(basename "$e")"; }
stage() { mkdir -p "$RUNNER_TEMP/engine-$1"; tar -xJf "$2" -C "$RUNNER_TEMP/engine-$1"; dir=$(dirname "$(find "$RUNNER_TEMP/engine-$1" -name chrome -type f | head -1)"); python3 scripts/linux/package.py --cpu x64 --out "$dir" --app-lib "$lib" --version 0.2.54 --no-ubo-seed --allow-host-glibc --fast --stage-only "$HOME/$1" 2>&1 | tail -2; echo "STEP stage $1 ${PIPESTATUS[0]} chrome $(sha256sum "$dir/chrome" | cut -c1-12)"; }
mkdir -p "$AGENT_DOWNLOADS/main-engine"; (cd "$AGENT_DOWNLOADS/main-engine" && curl -fsSL --retry 3 -O "$MAIN_ENGINE" && curl -fsSL --retry 3 -O "$MAIN_ENGINE.sha256"); pick "$NEW_APP"; engine "$BEFORE_KEY"; stage before "$e"; engine "$AFTER_KEY"; stage after "$e"
for x in "before lab/scroll-before.js" "after packages/ardiacore/ios/page_script.js"; do set -- $x; python3 - "$HOME/$1/lib/ardia/ardia" "$2" <<'P' || exit 1
import sys
binary, script = open(sys.argv[1], "rb").read(), open(sys.argv[2], "rb").read()
print("STEP", sys.argv[2], "compiled in:", binary.count(script))
sys.exit(binary.count(script) != 1)
P
done
sudo sysctl -qw kernel.apparmor_restrict_unprivileged_userns=0 || true
Xvfb :77 -screen 0 1100x760x24 >/dev/null 2>&1 & sleep 2; export DISPLAY=:77; openbox >/dev/null 2>&1 & sleep 1
for side in $ORDER; do timeout 300 dbus-run-session -- python3 lab/scroll-cost.py "$(find "$HOME/$side" -path '*bin/ardia' | head -1)" "$out" $side; echo "STEP ran $side $?"; sleep 2; done
exit 0
