set -uo pipefail
bash lab/close-tests.sh app
. scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
cargo test --locked -p gpui_linux --lib open_pickers 2>&1 | grep -aE "^test |^error|-->" | sed 's/^/RESULT linux /' | head -30
scripts/gpui-checks.sh --crates "ardia-app gpui_linux gpui_windows" clippy > /tmp/l.log 2>&1; echo "STEP clippy $?"; grep -aE -A9 "^(error|warning)" /tmp/l.log | head -60
cp lab/old/leaving.rs.txt crates/ardia-app/src/control_ops/windows/leaving.rs; cp lab/old/windows.rs.txt crates/ardia-app/src/control_ops/windows.rs
echo "RESULT ==== with the fixes taken out"
cargo test --locked -p ardia-app --lib -- close_warnings::platform 2>&1 | grep -aE "^test .*(FAILED|agreed)|^error|^test result|panicked" | sed 's/^/RESULT old /' | head -30
exit 0
