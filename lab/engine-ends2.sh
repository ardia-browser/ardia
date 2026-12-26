set -uo pipefail
out=$PWD/target/ends; mkdir -p "$out"; find "$AGENT_DOWNLOADS" -maxdepth 4 | head -20
tar -xzf "$(find "$AGENT_DOWNLOADS" -name artifact.tgz | head -1)" -C "$RUNNER_TEMP" || exit 1
lib=$RUNNER_TEMP/libardia_app_host.so; xz -dc "$(find "$RUNNER_TEMP" -name app.so.xz | head -1)" > "$lib"; chmod 755 "$lib"
bash scripts/linux/apt-install.sh dbus-user-session python3-gi libgtk-3-0t64 libnss3 libxss1 libasound2t64 libgbm1 xz-utils xvfb openbox xdotool imagemagick dbus-x11 binutils > "$out/apt.log" 2>&1; echo "STEP tools $?"
stage() { mkdir -p "$RUNNER_TEMP/engine-$1"; tar -xJf "$2" -C "$RUNNER_TEMP/engine-$1"; dir=$(dirname "$(find "$RUNNER_TEMP/engine-$1" -name chrome -type f | head -1)"); python3 scripts/linux/package.py --cpu x64 --out "$dir" --app-lib "$lib" --version 0.2.54 --no-ubo-seed --allow-host-glibc --fast --stage-only "$HOME/$1" 2>&1 | tail -2; echo "STEP stage $1 ${PIPESTATUS[0]} chrome $(sha256sum "$dir/chrome" | cut -c1-12)"; }
e=$(find "$AGENT_DOWNLOADS" -name 'ArdiaCore-*linux-x64.tar.xz' ! -name '*symbols*' ! -name '*source*' | head -1); echo "STEP engine $(basename "$e")"; (cd "$(dirname "$e")" && sha256sum -c "$(basename "$e").sha256") || exit 1
m=$MAIN_ENGINE; (cd "$RUNNER_TEMP" && curl -fsSL --retry 3 -O "$m" && curl -fsSL --retry 3 -O "$m.sha256" && sha256sum -c "$(basename "$m").sha256") || exit 1
stage patched "$e"; stage main "$RUNNER_TEMP/$(basename "$m")"
sudo sysctl -qw kernel.apparmor_restrict_unprivileged_userns=0 || true
mkdir -p "$RUNNER_TEMP/page"; for p in a b c d e; do echo "<title>page $p</title>" > "$RUNNER_TEMP/page/$p.html"; done
echo "<title>leave</title><body style='font:30px sans-serif'>hold <input id=i autofocus><script>onbeforeunload=e=>{e.preventDefault();e.returnValue='x'}</script>" > "$RUNNER_TEMP/page/leave.html"
python3 -I -m http.server 8791 --bind 127.0.0.1 --directory "$RUNNER_TEMP/page" >/dev/null 2>&1 &
Xvfb :77 -screen 0 1280x900x24 >/dev/null 2>&1 & sleep 2; DISPLAY=:77 openbox >/dev/null 2>&1 & sleep 1
go() { DISPLAY=:77 ONLY=$3 timeout 1500 dbus-run-session -- python3 -I lab/engine-ends2.py "$(find "$HOME/$1" -path '*bin/ardia' | head -1)" "$1" "$out" "$2" 2>&1 | grep -aE "^RESULT|Error"; }
for n in 1 2; do go main 3 term; go patched 3 term; done
go patched 3 term-busy,term-hup,hup,term-hup-busy,hup-main,zygotes-gone,gpu-gone
exit 0
