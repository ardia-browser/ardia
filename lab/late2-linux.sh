set -uo pipefail
out=$PWD/target/hup; mkdir -p "$out"; n=Ardia-0.2.53-linux-x64.tar.xz; u=https://github.com/ardia-browser/ardia/releases/download/v0.2.53
(cd "$RUNNER_TEMP" && curl -fsSL --retry 3 -O "$u/$n" && curl -fsSL --retry 3 -O "$u/$n.sha256" && sha256sum -c "$n.sha256") & get=$!
bash scripts/linux/apt-install.sh libgtk-3-0t64 libnss3 libxss1 libasound2t64 libgbm1 xz-utils xvfb openbox > "$out/apt.log" 2>&1; echo "STEP tools $?"; wait $get || exit 1
sudo sysctl -qw kernel.apparmor_restrict_unprivileged_userns=0 || true
mkdir -p "$HOME/a" "$HOME/f"; tar -xJf "$RUNNER_TEMP/$n" -C "$HOME/a"; tar -xJf "$RUNNER_TEMP/$n" -C "$HOME/f"; tar -xzf "$(find "$AGENT_DOWNLOADS" -name artifact.tgz | head -1)" -C "$RUNNER_TEMP" || exit 1; f=$(find "$HOME/f" -name libardia_app.so); xz -dc "$(find "$RUNNER_TEMP" -name app.so.xz | head -1)" > "$f"; chmod 755 "$f"; echo "STEP fixed $(sha256sum "$f" | cut -c1-12)"
if [ -n "${LIB:-}" ]; then f=$(find "$HOME/a" -name libardia_app.so); cp "$LIB" "$f"; chmod 755 "$f"; echo "STEP replaced $(sha256sum "$f" | cut -c1-12)"; fi
mkdir -p "$RUNNER_TEMP/page"; for p in a b c d e; do echo "<title>page $p</title>" > "$RUNNER_TEMP/page/$p.html"; done
python3 -I -m http.server 8791 --bind 127.0.0.1 --directory "$RUNNER_TEMP/page" >/dev/null 2>&1 &
Xvfb :77 -screen 0 1280x900x24 >/dev/null 2>&1 & sleep 2; export DISPLAY=:77; openbox >/dev/null 2>&1 & sleep 1
for side in a f; do [ $side = a ] && name=0.2.53 || name=with-16165
WAITS=0.3 timeout 1500 python3 -I lab/late2.py "$(find "$HOME/$side" -maxdepth 3 -path '*bin/ardia' | head -1)" "$RUNNER_TEMP/out-$side" 2 2>&1 | sed "s/^RESULT {/RESULT {\"side\": \"$name\", /"; done
exit 0
