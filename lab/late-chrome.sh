set -uo pipefail
bash scripts/linux/apt-install.sh xvfb openbox dbus-x11 > "$RUNNER_TEMP/apt.log" 2>&1; echo "STEP tools $?"
command -v google-chrome-stable >/dev/null || { curl -fsSL --retry 3 -o "$RUNNER_TEMP/chrome.deb" https://dl.google.com/linux/direct/google-chrome-stable_current_amd64.deb && sudo apt-get install -y "$RUNNER_TEMP/chrome.deb" > "$RUNNER_TEMP/chrome.log" 2>&1; echo "STEP chrome $?"; }
echo "STEP version $(google-chrome-stable --version)"; sudo sysctl -qw kernel.apparmor_restrict_unprivileged_userns=0 || true
Xvfb :77 -screen 0 1280x900x24 >/dev/null 2>&1 & sleep 2; export DISPLAY=:77; openbox >/dev/null 2>&1 & sleep 1
real=$(readlink -f "$(command -v google-chrome-stable)"); real="$(dirname "$real")/chrome"; echo "STEP app $real"
WAITS=0.3,6 timeout 2400 dbus-run-session -- python3 -I lab/late-chrome.py "$real" "$RUNNER_TEMP/out" 2 2>&1
exit 0
