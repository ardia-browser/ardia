set -uo pipefail
bash scripts/linux/apt-install.sh libglib2.0-dev libdbus-1-dev > /tmp/apt 2>&1; echo "STEP apt $?"
(cd engine/ardiacore-linux/tests && python3 -m unittest test_app_host > /tmp/ah 2>&1; echo "STEP test_app_host $?"; grep -aE "Error|FAILED" /tmp/ah | head -6)
GPUI_CHECKS_HERE=1 scripts/gpui-checks.sh --crates ardia-app,ardia-ui,ardia-engine check clippy > /tmp/ck 2>&1; echo "STEP checks $?"; grep -aE -A6 "^error" /tmp/ck | head -60
exit 0
