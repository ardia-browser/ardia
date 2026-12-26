set -uo pipefail
out=$PWD/target/keys; mkdir -p "$out"
for r in "$NEW_APP"; do mkdir -p "$RUNNER_TEMP/apps/$r"; tar -xzf "$(find "$AGENT_DOWNLOADS" -path "*$r*" -name artifact.tgz | head -1)" -C "$RUNNER_TEMP/apps/$r" || exit 1; done
pick() { lib=$RUNNER_TEMP/libardia_app_host.so; xz -dc "$(find "$RUNNER_TEMP/apps/$1" -name app.so.xz | head -1)" > "$lib"; chmod 755 "$lib"; echo "STEP app $1 $(sha256sum "$lib" | cut -c1-12)"; }
n=ArdiaCore-$KEY-linux-x64.tar.xz; u=https://github.com/ardia-browser/ardia/releases/download/engine-$KEY; (cd "$RUNNER_TEMP" && curl -fsSL --retry 3 -O "$u/$n" && curl -fsSL --retry 3 -O "$u/$n.sha256" && sha256sum -c "$n.sha256") & get=$!
bash scripts/linux/apt-install.sh libgtk-3-0t64 libnss3 libxss1 libasound2t64 libgbm1 xz-utils xvfb openbox xdotool x11-xkb-utils xkb-data imagemagick python3-pil ffmpeg dbus-x11 binutils > "$out/apt.log" 2>&1; echo "STEP tools $? node $(node --version)"; wait $get || exit 1
e=$RUNNER_TEMP/$n
stage() { mkdir -p "$RUNNER_TEMP/engine-$1"; tar -xJf "$2" -C "$RUNNER_TEMP/engine-$1"; dir=$(dirname "$(find "$RUNNER_TEMP/engine-$1" -name chrome -type f | head -1)"); python3 scripts/linux/package.py --cpu x64 --out "$dir" --app-lib "$lib" --version 0.2.54 --no-ubo-seed --allow-host-glibc --fast --stage-only "$HOME/$1" 2>&1 | tail -2; echo "STEP stage $1 ${PIPESTATUS[0]} chrome $(sha256sum "$dir/chrome" | cut -c1-12)"; }
pick "$NEW_APP"; stage final "$e"
sudo sysctl -qw kernel.apparmor_restrict_unprivileged_userns=0 || true
Xvfb :77 -screen 0 1100x760x24 >/dev/null 2>&1 & sleep 2; export DISPLAY=:77; openbox >/dev/null 2>&1 & sleep 1
bin=$(find "$HOME/final" -path '*bin/ardia' | head -1)
timeout 300 dbus-run-session -- python3 lab/keys2.py "$bin" "$out" keys; echo "STEP ran keys $?"; sleep 2
timeout 300 dbus-run-session -- python3 lab/swipe2.py "$bin" "$out" swipe; echo "STEP ran swipe $?"
exit 0
