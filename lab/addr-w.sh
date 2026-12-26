set -uo pipefail
. scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
bash lab/app-dll.sh & a=$!; wait $a
cargo clippy --locked --no-deps -p ardia-app -p ardia-ui --all-targets -- -D warnings > /tmp/c.log 2>&1; echo "STEP windows clippy $?"; grep -aE -A8 "^error" /tmp/c.log | head -30
exit 0
