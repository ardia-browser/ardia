set -uo pipefail
out=$PWD/target/keys; mkdir -p "$out"; v=0.2.53; n=Ardia-$v-linux-x64.tar.xz; u=https://github.com/ardia-browser/ardia/releases/download/v$v
(cd "$RUNNER_TEMP" && curl -fsSL --retry 3 -O "$u/$n" && curl -fsSL --retry 3 -O "$u/$n.sha256" && sha256sum -c "$n.sha256") & get=$!
bash scripts/linux/apt-install.sh xvfb openbox xdotool imagemagick libgtk-3-0t64 libnss3 libxss1 libasound2t64 libgbm1 dbus-x11 xz-utils > "$out/apt.log" 2>&1; echo "STEP tools $?"; wait $get || exit 1
sudo sysctl -qw kernel.apparmor_restrict_unprivileged_userns=0 || true
mkdir -p "$HOME/stable"; tar -xJf "$RUNNER_TEMP/$n" -C "$HOME/stable"
Xvfb :77 -screen 0 1100x760x24 >/dev/null 2>&1 & sleep 2; export DISPLAY=:77; openbox >/dev/null 2>&1 & sleep 1
timeout 300 dbus-run-session -- python3 -I lab/firstclick.py "$(find "$HOME/stable" -maxdepth 3 -path '*bin/ardia' | head -1)" "$out" stable; echo "STEP keys $?"
exit 0
