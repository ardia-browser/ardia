set -uo pipefail
. scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
scripts/gpui-checks.sh --crates ardia-app,ardia-engine clippy > /tmp/l.log 2>&1; echo "STEP clippy $?"; grep -aE -A9 "^(error|warning)" /tmp/l.log | head -60; tail -3 /tmp/l.log
t() { cargo test --locked -p ardia-app --lib -- agreed 2>&1 | grep -aE "^test |^error|panicked" | sed "s/^/RESULT $1 /;s/ ok$/ passed/" | head -30; }
t new
cp lab/old/leaving.rs.txt crates/ardia-app/src/control_ops/windows/leaving.rs; cp lab/old/windows.rs.txt crates/ardia-app/src/control_ops/windows.rs
t old
exit 0
