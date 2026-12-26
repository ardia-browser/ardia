#!/usr/bin/env bash
set -u
export SETTINGS_AT=416,214 TAB_Y=244
D=$((60+LAB_N)); mkdir -p $LAB_TMP/home $LAB_TMP/bin; mkdir -m 700 -p $LAB_TMP/run; chmod 700 $LAB_TMP
export HOME=$LAB_TMP/home XDG_RUNTIME_DIR=$LAB_TMP/run XDG_SESSION_TYPE=x11 DISPLAY=:$D LIBGL_ALWAYS_SOFTWARE=1; unset WAYLAND_DISPLAY XDG_CONFIG_HOME XDG_DATA_HOME XDG_CACHE_HOME XDG_STATE_HOME
ln -s $LAB_CLI $LAB_TMP/bin/ardia; export PATH=$LAB_TMP/bin:$PATH
Xvfb :$D -screen 0 1600x1000x24 > $LAB_TMP/xvfb.log 2>&1 & XV=$!
for i in $(seq 50); do xdotool getdisplaygeometry >/dev/null 2>&1 && break; sleep .1; done
printf 'default_border none\ndefault_floating_border none\nfocus_follows_mouse no\n' > $LAB_TMP/i3.conf; case ${WM:-i3} in i3) i3 -c $LAB_TMP/i3.conf > $LAB_TMP/i3.log 2>&1 & ;; none) ;; *) $WM > $LAB_TMP/wm.log 2>&1 & ;; esac
if [ "${FCITX:-}" = 1 ]; then
  mkdir -p $HOME/.config/fcitx5; printf '[Groups/0]\nName=Default\nDefault Layout=us\nDefaultIM=keyboard-us\n\n[Groups/0/Items/0]\nName=keyboard-us\nLayout=\n\n[GroupOrder]\n0=Default\n' > $HOME/.config/fcitx5/profile
  LC_ALL=C.UTF-8 dbus-run-session fcitx5 --disable=classicui,notificationitem,kimpanel,virtualkeyboard,notifications,wayland,waylandim > $LAB_TMP/fcitx.log 2>&1 & sleep 3; export XMODIFIERS=@im=fcitx; echo "fcitx5 $(fcitx5 --version)"
fi
sleep 1; timeout ${LIMIT:-170} python3 $(dirname $0)/ik.py "$@"; echo "exit $?"; kill $XV
