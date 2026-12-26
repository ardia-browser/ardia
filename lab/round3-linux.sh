set -uo pipefail
. scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
scripts/gpui-checks.sh --crates ardia-app,gpui_linux clippy > /tmp/l.log 2>&1; echo "STEP clippy $?"; grep -aE -A9 "^(error|warning)" /tmp/l.log | head -60; tail -3 /tmp/l.log
cp lab/old/leaving.rs.txt crates/ardia-app/src/control_ops/windows/leaving.rs; cp lab/old/windows.rs.txt crates/ardia-app/src/control_ops/windows.rs
cargo test --locked -p ardia-app --lib -- agreed 2>&1 | grep -aE "^test |^error|panicked|^nothing|^nobody" | sed 's/^/RESULT old /' | head -30
exit 0
