set -uo pipefail
. scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
(cargo test --locked -p ardia-app --lib -- plugins a_launcher_swap_waits 2>&1; cargo test --locked -p ardia-fs --lib 2>&1) | grep -aE "FAILED|^test result|^error|panicked" -A6 | sed "s/^/RESULT /" | head -30
scripts/gpui-checks.sh --crates ardia-app,ardia-fs clippy > /tmp/l.log 2>&1; echo "STEP clippy $?"; grep -aE -A9 "^error" /tmp/l.log | head -40
exit 0
