set -uo pipefail
GPUI_CHECKS_HERE=1 bash scripts/gpui-checks.sh --crates ardia-app,ardia-ui,ardia-engine check clippy > ck.log 2>&1; echo "STEP checks $?"; grep -aE -A6 "^error" ck.log | head -60; tail -3 ck.log
exit 0
