set -euo pipefail
scripts/linux/apt-install.sh xvfb xauth i3 ffmpeg xdotool sway grim wtype libvulkan1 mesa-vulkan-drivers dbus-x11 libgtk-3-0t64 libnss3 libasound2t64 libgbm1 bubblewrap
scripts/agent/film-linux-app before --before "$1" --out target/before
scripts/agent/film-linux-app after --out target/after
engine=$(packages/ardiacore/scripts/fetch-engine.sh --arch linux-x86_64 --nearest --deepen | tail -1)
for side in before after; do
  python3 scripts/linux/package.py --cpu x64 --out "$engine" --app-lib "target/$side/libardia_app_host.so" --version 0.0.1 --stage-only "target/stage-$side" --allow-host-glibc --no-ubo-seed --fast
done
find target/stage-after -maxdepth 4 -name 'ardia*' | head
sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0 || true
mkdir -p target/realapp
export XDG_RUNTIME_DIR=$(mktemp -d); chmod 700 "$XDG_RUNTIME_DIR"
for side in before after; do
  root=$(dirname "$(find "$PWD/target/stage-$side" -name ardia -type f -perm -u+x | grep '/bin/\|/ardia$' | head -1)")
  n=3; [ $side = after ] && n=5
  xvfb-run -a -s "-screen 0 1400x900x24" bash -c "i3 -c /dev/null >/dev/null 2>&1 & sleep 1; node realapp/drive.mjs '$root' $side x11 $n target/realapp"
  node realapp/sway.mjs "$root" $side wayland $n target/realapp
done
cat target/realapp/*/log.txt | grep -E "RESULT|SUMMARY"
