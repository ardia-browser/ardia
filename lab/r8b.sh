set -uo pipefail
. scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
scripts/gpui-checks.sh --crates ardia-app clippy > /tmp/l.log 2>&1; echo "STEP clippy $?"; grep -aE -A9 "^error" /tmp/l.log | head -60
exit 0
