set -uo pipefail
mkdir -p target/marks; out=$PWD/target/marks
get() { n=Ardia-$1-linux-x64.tar.xz; u=https://github.com/ardia-browser/ardia/releases/download/v$1; (cd "$RUNNER_TEMP" && curl -fsSL --retry 3 -O "$u/$n" && curl -fsSL --retry 3 -O "$u/$n.sha256" && sha256sum -c "$n.sha256"); }
get 0.2.53 & a=$!; get 0.2.53-nightly.7 & b=$!
bash scripts/linux/apt-install.sh dbus-user-session python3-gi libgtk-3-0t64 libnss3 libxss1 libasound2t64 libgbm1 xz-utils xvfb openbox xdotool imagemagick dbus-x11 > "$out/apt.log" 2>&1; echo "STEP tools $?"
wait $a || exit 1; wait $b || exit 1
cut -d= -f1 /etc/environment | grep -E 'XDG|DBUS|WAYLAND|DISPLAY' | tr '\n' ' '; sudo sed -i -E '/^(XDG_|DBUS_)/d' /etc/environment; sudo useradd -m -s /bin/bash lab 2>/dev/null; sudo loginctl disable-linger lab 2>/dev/null
for pair in stable:0.2.53 n7:0.2.53-nightly.7; do side=${pair%%:*}; t="$RUNNER_TEMP/Ardia-${pair#*:}-linux-x64.tar.xz"
  sudo -u lab mkdir -p /home/lab/$side; sudo -u lab tar -xJf - -C /home/lab/$side < "$t"; mkdir -p "$HOME/$side"; tar -xJf "$t" -C "$HOME/$side"; done
sudo sysctl -qw kernel.apparmor_restrict_unprivileged_userns=0 || true
d=/home/lab/.config/systemd/user/org.gnome.Shell@wayland.service.d; sudo -u lab mkdir -p $d
printf '[Service]\nExecStart=\nExecStart=/usr/bin/gnome-shell --headless --virtual-monitor 1280x900\n' | sudo -u lab tee $d/headless.conf > /dev/null
mkdir -p "$RUNNER_TEMP/page"; for p in a b c d e; do echo "<title>page $p</title>" > "$RUNNER_TEMP/page/$p.html"; done
python3 -I -m http.server 8791 --bind 127.0.0.1 --directory "$RUNNER_TEMP/page" >/dev/null 2>&1 &
Xvfb :77 -screen 0 1280x900x24 >/dev/null 2>&1 & sleep 2; DISPLAY=:77 openbox >/dev/null 2>&1 & sleep 1
Xvfb :79 -ac -screen 0 1280x900x24 >/dev/null 2>&1 & sleep 1
sudo cp lab/quit-session.py /home/lab/; sudo chmod 755 /home/lab/quit-session.py
for side in stable n7; do for mode in all-term-hup all-term quit; do
  DISPLAY=:77 timeout 1500 dbus-run-session -- python3 -I lab/saves-marks.py "$(find "$HOME/$side" -maxdepth 3 -path '*bin/ardia' | head -1)" $mode "$out" 2 0.05,1.0,6.0 2>&1 | sed "s/^RESULT /RESULT $side /" | tee -a "$out/more.log"; rm -rf "$HOME"/s-*
done; done
exit 0
