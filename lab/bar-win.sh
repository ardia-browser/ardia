set -uo pipefail
. scripts/lib/cargo-path.sh 2>/dev/null; command -v ardia_cargo_on_path > /dev/null && ardia_cargo_on_path cargo
cargo clippy --locked -p gpui_windows -p ardia-app -- -D warnings > cl.log 2>&1; echo "STEP clippy $?"; grep -aE "^error|^  *-->" cl.log | head -30
exit 0
