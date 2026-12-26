#!/usr/bin/env bash
set -eu
L=$PWD/ik-lab; W=$RUNNER_TEMP/ik; mkdir -p $W; OUT=$PWD/target/${LAB_PART:-ik}; mkdir -p $OUT; KEY=c203d5f867eb
(scripts/linux/apt-install.sh xvfb i3-wm openbox xfwm4 xauth xdotool xclip imagemagick sway wtype wl-clipboard grim fcitx5 fcitx5-modules fcitx5-data fcitx5-chinese-addons fcitx5-pinyin ibus libxkbcommon-tools kwin-wayland libvulkan1 mesa-vulkan-drivers libgtk-3-0t64 libnss3 libasound2t64 libgbm1 dbus-x11 zstd libxkbcommon-x11-0 > $W/apt.log 2>&1 || { tail -20 $W/apt.log; exit 1; }) & A=$!
(cd $W; F=ArdiaCore-$KEY-linux-x64.tar.xz; curl -fsSLO https://github.com/ardia-browser/ardia/releases/download/engine-$KEY/$F; echo "e73f0097685b00ab778f3777ee6901c38e59075189ffc805fd1e859645c8d751  $F" | sha256sum -c; mkdir engine; tar -xf $F -C engine) & B=$!
(cd $W; F=ardia-cli-0.2.53-nightly.5-linux-x64.tar.gz; U=https://github.com/ardia-browser/ardia/releases/download/v0.2.53-nightly.5; curl -fsSLO $U/$F; curl -fsSLO $U/$F.sha256; sha256sum -c $F.sha256; mkdir cli; tar -xf $F -C cli) & C=$!
wait $A; wait $B; wait $C; ls /usr/lib/x86_64-linux-gnu/fcitx5 | grep -i wayland || true
for p in before:$BEFORE_RUN after:$AFTER_RUN; do s=${p%%:*}; mkdir $W/dl-$s; tar -I "zstd -d -T0" -xf $AGENT_DOWNLOADS/${p##*:}/linux-ci-bins-x64/linux-bins.tar.zst -C $W/dl-$s; cp -al $W/engine/ardiacore-linux-x64 $W/$s; rm -f $W/$s/libardia_app.so; cp $(find $W/dl-$s -name libardia_app_host.so | head -1) $W/$s/libardia_app.so; echo "$s $(sha256sum $W/$s/libardia_app.so | cut -c1-16)"; done
sudo sysctl -qw kernel.apparmor_restrict_unprivileged_userns=0 || true
export LAB_EXT=$L/ext LAB_CLI=$(find $W/cli -path '*/bin/ardia' | head -1) LIMIT=290
i=0; while read -r b side what tag env; do
  [ -n "$b" ] || continue; i=$((i+1)); t=$b-$side-$tag
  env $env LAB_N=$i LAB_TMP=$W/s$i LAB_GATE=$W/gate-$i LAB_PORT=$((8950+i)) LAB_OUT=$OUT bash $L/$b.sh $W/$side $t $([ $b = x ] && echo x11 || echo wayland) $what > $OUT/$t.txt 2>&1 < /dev/null &
  [ $((i % ${WIDTH:-4})) = 0 ] && wait
done < $L/jobs.txt; wait
for f in $OUT/*.txt; do echo "=== $f"; cat $f; done
