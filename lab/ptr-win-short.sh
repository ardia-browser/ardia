set -uo pipefail
. scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
cargo test --locked -p ardia-fs --lib 2>&1 | grep -aE "FAILED|^test result|^error|panicked|swap_wait" -A6 | sed "s/^/RESULT fs /;s/ ok$/ passed/" | head -60
cargo test --locked -p ardia-app --lib -- plugins::programs plugins::os_fs 2>&1 | tee /tmp/a.log | grep -aE "FAILED|^test result|^error|panicked|held_for_a|swap_waits|concurrent_readers" -A3 | sed "s/^/RESULT app /;s/ ok$/ passed/" | head -60
cargo clippy --locked --no-deps -p ardia-fs -p ardia-app --all-targets -- -D warnings > /tmp/c.log 2>&1; echo "STEP windows clippy $?"; grep -aE -A8 "^error" /tmp/c.log | head -60
exit 0
