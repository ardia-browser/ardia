set -uo pipefail
out=$PWD/target/kit; rm -rf "$out"; mkdir -p "$out"; v=0.2.53; u=https://github.com/ardia-browser/ardia/releases/download/v$v
case "$RUNNER_OS" in
macOS)
  curl -fsSL --retry 3 -o "$RUNNER_TEMP/a.zip" "$u/Ardia-$v.zip" & get=$!
  python3 -m venv "$RUNNER_TEMP/py" && "$RUNNER_TEMP/py/bin/pip" -q install pyobjc-framework-Quartz 2>&1 | tail -1; echo "STEP tools $?"; wait $get || exit 1
  mkdir -p "$HOME/t"; ditto -xk "$RUNNER_TEMP/a.zip" "$HOME/t"; app=$(find "$HOME/t" -maxdepth 2 -name '*.app' | head -1); xattr -cr "$app"; codesign --force --deep --sign - "$app" 2>&1 | tail -1
  perl -e 'alarm 420; exec @ARGV' "$RUNNER_TEMP/py/bin/python" -B lab/kit.py "$app/Contents/MacOS/Ardia" "$out" macOS; echo "STEP kit $?";;
Windows)
  T=$(cygpath -u "$RUNNER_TEMP"); (cd "$T" && curl -fsSL --retry 3 -O "$u/Ardia-$v-windows-x64-setup.exe" && curl -fsSL --retry 3 -O "$u/Ardia-$v-windows-x64-setup.exe.sha256" && sha256sum -c "Ardia-$v-windows-x64-setup.exe.sha256") & a=$!; python -m pip -q install pillow 2>&1 | tail -1; wait $a || exit 1
  printf '%s\n' "\$r = Start-Process \"\$env:RUNNER_TEMP\\Ardia-$v-windows-x64-setup.exe\" -ArgumentList '/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/CURRENTUSER','/NOICONS',\"/DIR=\$env:RUNNER_TEMP\\ardia\" -Wait -PassThru; \"installer \$(\$r.ExitCode)\"" '(New-Object -ComObject Shell.Application).MinimizeAll()' > "$T/setup.ps1"
  powershell -NoProfile -ExecutionPolicy Bypass -File "$(cygpath -w "$T/setup.ps1")"; taskkill //F //IM Ardia.exe //T > /dev/null 2>&1; sleep 2
  timeout 420 python -B lab/kit.py "$(cygpath -w "$T/ardia")" "$(cygpath -w "$out")" Windows; echo "STEP kit $?";;
Linux)
  (cd "$RUNNER_TEMP" && curl -fsSL --retry 3 -O "$u/$LINUX_FILE" && curl -fsSL --retry 3 -O "$u/$LINUX_FILE.sha256" && sha256sum -c "$LINUX_FILE.sha256") & get=$!
  bash scripts/linux/apt-install.sh libgtk-3-0t64 libnss3 libxss1 libasound2t64 libgbm1 xz-utils xvfb openbox xdotool x11-utils imagemagick dbus-x11 > "$out/apt.log" 2>&1; echo "STEP tools $?"; wait $get || exit 1
  mkdir -p "$HOME/app"; tar -xf "$RUNNER_TEMP/$LINUX_FILE" -C "$HOME/app"; sudo sysctl -qw kernel.apparmor_restrict_unprivileged_userns=0 || true
  Xvfb :77 -screen 0 1100x760x24 >/dev/null 2>&1 & sleep 2; export DISPLAY=:77; openbox >/dev/null 2>&1 & sleep 1
  xdotool getactivewindow > /dev/null 2>&1; echo "STEP a window is active: exit $?"; sleep 60 & idle=$!; b=$(date +%s); said=$(python3 -B scripts/agent/real_input.py --pid $idle --wait 3 key y 2>&1); echo "STEP empty desktop exit $? after $(($(date +%s) - b)) s: $said"; kill $idle
  timeout 420 dbus-run-session -- python3 -B lab/kit.py "$(find "$HOME/app" -path '*bin/ardia' | head -1)" "$out" Linux; echo "STEP kit $?";;
esac
exit 0
