#!/usr/bin/env bash
set -u
mkdir -p $LAB_TMP/home/.config/fcitx5 $LAB_TMP/bin; mkdir -m 700 -p $LAB_TMP/run; chmod 700 $LAB_TMP
export HOME=$LAB_TMP/home XDG_RUNTIME_DIR=$LAB_TMP/run XDG_CONFIG_HOME=$LAB_TMP/home/.config LIBGL_ALWAYS_SOFTWARE=1 LC_ALL=C.UTF-8 KWIN_WAYLAND_NO_PERMISSION_CHECKS=1 KWIN_COMPOSE=Q KWIN_IM_SHOW_ALWAYS=1 XDG_CURRENT_DESKTOP=KDE XDG_SESSION_TYPE=wayland; unset DISPLAY WAYLAND_DISPLAY XDG_DATA_HOME XDG_CACHE_HOME XDG_STATE_HOME
ln -s $LAB_CLI $LAB_TMP/bin/ardia; export PATH=$LAB_TMP/bin:$PATH; T=$2
printf '[Groups/0]\nName=Default\nDefault Layout=us\nDefaultIM='${IME:-keyboard-us}'\n\n[Groups/0/Items/0]\nName='${IME:-keyboard-us}'\nLayout=\n\n[GroupOrder]\n0=Default\n' > $HOME/.config/fcitx5/profile
cat > $LAB_TMP/im.sh <<I
#!/bin/sh
WAYLAND_DEBUG=1 exec fcitx5 --disable=classicui,notificationitem,kimpanel,virtualkeyboard,notifications,xcb,xim > $LAB_OUT/$T-fcitx.log 2>&1
I
chmod +x $LAB_TMP/im.sh; eval "$(dbus-launch --sh-syntax)"
IM=(); [ "${FCITX:-}" = 1 ] && IM=(--inputmethod $LAB_TMP/im.sh)
if [ "${IBUS:-}" = 1 ]; then
  printf '#!/bin/sh\nWAYLAND_DEBUG=1 exec /usr/libexec/ibus-ui-gtk3 --enable-wayland-im --exec-daemon --daemon-args "--xim --panel disable" > %s 2>&1\n' $LAB_OUT/$T-fcitx.log > $LAB_TMP/im.sh; IM=(--inputmethod $LAB_TMP/im.sh)
fi
kwin_wayland --virtual --width 1600 --height 1000 --no-lockscreen --no-global-shortcuts --socket wl-ik "${IM[@]}" > $LAB_OUT/$T-kwin.log 2>&1 & KW=$!
for i in $(seq 80); do [ -S $XDG_RUNTIME_DIR/wl-ik ] && break; sleep .1; done; sleep 3; export WAYLAND_DISPLAY=wl-ik KWIN=1 XMODIFIERS=@im=fcitx
echo "$(kwin_wayland --version) alive: $(kill -0 $KW && echo yes) fcitx5: $(pgrep -c fcitx5) ibus: $(pgrep -c ibus)"
timeout ${LIMIT:-170} python3 $(dirname $0)/ik.py "$@"; echo "exit $?"
python3 $(dirname $0)/kwlog.py $LAB_OUT/$T/app.log $LAB_OUT/$T-fcitx.log; kill $KW; kill $DBUS_SESSION_BUS_PID
