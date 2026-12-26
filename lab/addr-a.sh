set -uo pipefail
. scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
scripts/gpui-checks.sh --crates ardia-app,ardia-ui clippy > /tmp/l.log 2>&1; echo "STEP clippy $?"; grep -aE -A9 "^error" /tmp/l.log | head -40
cargo test --locked -p ardia-ui --lib > /tmp/u.log 2>&1; echo "STEP ardia-ui $?"; grep -aE "^test result|FAILED|panicked|^error" -A4 /tmp/u.log | sed 's/^/RESULT /' | head -20; grep -a "extension_shortcut_keys" /tmp/u.log | sed 's/^/RESULT /;s/ ok$/ passed/' | head
cargo test --locked -p gpui -p gpui_linux --lib > /tmp/g.log 2>&1; echo "STEP gpui $?"; grep -aE "^test result|FAILED|panicked|^error" -A4 /tmp/g.log | sed 's/^/RESULT /' | head -20
exit 0
