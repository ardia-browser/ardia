set -uo pipefail
. scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
scripts/gpui-checks.sh --crates ardia-app clippy > /tmp/l.log 2>&1; echo "STEP clippy $?"; grep -aE -A9 "^error" /tmp/l.log | head -40
cargo test --locked -p gpui_linux --lib 2>&1 | grep -aE "FAILED|^test result|^error|panicked|open_pickers" -A4 | sed 's/^/RESULT linux /;s/ ok$/ passed/' | head -20
exit 0
