#!/usr/bin/env bash
set -euo pipefail
O=$PWD/$1; SIDE=$2; shift 2; mkdir -p "$O"; W=$(mktemp -d); [ -n "$W" ]; mkdir -p "$W/engine" "$W/cli" "$W/dl" "$W/out"; cp -r uh-lin/. "$W/"
R=https://github.com/ardia-browser/ardia/releases/download; D=$AGENT_DOWNLOADS
get(){ curl -fsSL --retry 3 -o "$W/dl/$2" "$R/$1/$2"; }
( get v0.2.53-nightly.5 ardia-cli-0.2.53-nightly.5-linux-x64.tar.gz; tar -xzf "$W/dl/ardia-cli-0.2.53-nightly.5-linux-x64.tar.gz" -C "$W/cli" ) &
printf '%s\n' 'FROM ubuntu:24.04' 'RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends sway wtype grim seatd python3 procps ca-certificates dbus dbus-x11 xvfb xdotool imagemagick ffmpeg fonts-dejavu-core fonts-liberation libgtk-3-0t64 libnss3 libgbm1 libasound2t64 libvulkan1 mesa-vulkan-drivers libgl1-mesa-dri libgl1 libegl1 libxkbcommon-x11-0 libcups2t64 libxss1 libxtst6 libwayland-client0 libwayland-cursor0 libsecret-1-0 xkb-data && rm -rf /var/lib/apt/lists/*' | docker build -q -t uh - & I=$!
if [ "$SIDE" = before ]; then
  get "$BEFORE_TAG" "$BEFORE_TAR"; mkdir "$W/un"; tar -xf "$W/dl/$BEFORE_TAR" -C "$W/un"; mv "$(dirname "$(find "$W/un" -name libardia_app.so | head -1)")"/* "$W/engine/"
else
  if [ "$SIDE" = base ]; then D2=$W/dl; for x in '' .sha256; do get "$BASE_TAG" "ArdiaCore-${BASE_TAG#engine-}-linux-x64.tar.xz$x"; done; else D2=$D; fi
  A=$(find "$D2" -name 'ArdiaCore-*-linux-x64.tar.xz' ! -name '*symbols*' | head -1); (cd "$(dirname "$A")" && sha256sum -c "$(basename "$A").sha256")
  mkdir "$W/un"; tar -xJf "$A" -C "$W/un"; mv "$(dirname "$(find "$W/un" -name chrome -type f | head -1)")"/* "$W/engine/"
  if [ -n "${APP_LIB:-}" ]; then cp "$APP_LIB" "$W/engine/libardia_app.so"; else tar --zstd -xf "$(find "$D" -name linux-bins.tar.zst | head -1)" -C "$W/un" libardia_app_host.so; mv "$W/un/libardia_app_host.so" "$W/engine/libardia_app.so"; fi
fi
wait $I; wait; ln -sfn "$(cd "$W" && find cli -path '*/bin/ardia' | head -1 | sed 's|^|/w/|')" "$W/ardia-cli"
sha256sum "$W/engine/chrome" "$W/engine/libardia_app.so"; nproc; free -m | sed -n 2p
n=0; pids=(); for job in "$@"; do IFS=: read -r mode disp rep <<<"$job"; n=$((n+1)); name=$mode-$disp${rep:+-$rep}; d=wayland; [ "$disp" = x11 ] && d=":$((10+n))"
  timeout 2700 docker run --rm --name "uh-$name" --init --memory 7g --shm-size 2g -v "$W:/w" --entrypoint bash uh -c "ln -s \$(readlink /w/ardia-cli) /tmp/ardia-cli; mkdir -p /root/uh; chmod 700 /root /root/uh; eval \$(dbus-launch --sh-syntax); cd /w; python3 -u scen.py $name /w/engine $d $((8800+n)) $mode; chown -R $(id -u):$(id -g) /w/out/$name" > "$O/$name.log" 2>&1 & pids+=($!); sleep 3; done
for p in "${pids[@]}"; do wait "$p" || echo "a scenario ended $?"; done
cp -r "$W/out/." "$O/"; for f in "$O"/*.log; do echo "== $(basename "$f") $(grep -c ' PASS ' "$f") pass, $(grep -c ' FAIL ' "$f") fail, $(tail -1 "$f" | cut -c1-80)"; grep ' FAIL ' "$f" | cut -c1-400 || true; done
