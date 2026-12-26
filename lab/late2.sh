set -uo pipefail
. scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
cargo test --locked -p ardia-app --lib -- says_yes_late 2>&1 | grep -aE "^test |^error|panicked|against" | sed "s/^/RESULT new /;s/ ok$/ passed/" | cut -c1-240
scripts/gpui-checks.sh --crates ardia-app clippy > /tmp/l.log 2>&1; echo "STEP clippy $?"; grep -aE -A9 "^error" /tmp/l.log | head -40
exit 0
