set -uo pipefail
. scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
scripts/gpui-checks.sh --crates ardia-app,ardia-engine clippy > /tmp/l.log 2>&1; echo "STEP clippy $?"; grep -aE -A9 "^error" /tmp/l.log | head -60
cargo test --locked -p ardia-engine > /tmp/e.log 2>&1; echo "STEP ardia-engine $?"; grep -aE "^test result|FAILED|panicked|^error" -A4 /tmp/e.log | sed 's/^/RESULT /' | head -20
exit 0
