#!/usr/bin/env bash
set -u
export SETTINGS_AT=440,234 TAB_Y=224
mkdir -p $LAB_TMP/home $LAB_TMP/bin; mkdir -m 700 -p $LAB_TMP/run; chmod 700 $LAB_TMP
export HOME=$LAB_TMP/home XDG_RUNTIME_DIR=$LAB_TMP/run WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 LIBGL_ALWAYS_SOFTWARE=1; unset DISPLAY XDG_CONFIG_HOME XDG_DATA_HOME XDG_CACHE_HOME XDG_STATE_HOME
ln -s $LAB_CLI $LAB_TMP/bin/ardia; export PATH=$LAB_TMP/bin:$PATH
printf 'output HEADLESS-1 resolution 1600x1000 position 0 0\ndefault_border none\nfocus_follows_mouse no\nxwayland disable\nseat seat0 fallback true\nfor_window [title="Settings"] floating enable\n' > $LAB_TMP/sway.conf
sway -c $LAB_TMP/sway.conf > $LAB_TMP/sway.log 2>&1 & SW=$!
for i in $(seq 100); do s=$(ls $XDG_RUNTIME_DIR/sway-ipc.*.sock 2>/dev/null); [ -n "$s" ] && break; sleep .1; done
export SWAYSOCK=$s WAYLAND_DISPLAY=$(basename $(ls -d $XDG_RUNTIME_DIR/wayland-* | grep -v lock | head -1)) XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=sway
python3 $(dirname $0)/pointer.py > $LAB_TMP/pointer.log 2>&1 &
mkfifo $LAB_TMP/keys; wtype - < $LAB_TMP/keys > $LAB_TMP/wtype.log 2>&1 & exec 7> $LAB_TMP/keys; sleep .5
if [ "${FCITX:-}" = 1 ]; then
  mkdir -p $HOME/.config/fcitx5; printf '[Groups/0]\nName=Default\nDefault Layout=us\nDefaultIM='${IME:-keyboard-us}'\n\n[Groups/0/Items/0]\nName='${IME:-keyboard-us}'\nLayout=\n\n[GroupOrder]\n0=Default\n' > $HOME/.config/fcitx5/profile
  WAYLAND_DEBUG=1 LC_ALL=C.UTF-8 dbus-run-session fcitx5 --disable=classicui,notificationitem,kimpanel,virtualkeyboard,notifications,xcb,xim > $LAB_OUT/$2-fcitx.log 2>&1 & sleep 3; export XMODIFIERS=@im=fcitx
  echo "fcitx5 $(fcitx5 --version) running: $(pgrep -xc fcitx5)"
fi
timeout ${LIMIT:-170} python3 $(dirname $0)/ik.py "$@"; echo "exit $?"; [ "${FCITX:-}" = 1 ] && python3 $(dirname $0)/fclog.py $LAB_OUT/$2-fcitx.log; kill $SW
