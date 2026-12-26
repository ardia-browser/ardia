set -uo pipefail
t() { cargo test -p ardia-platform -p ardia-state 2>&1 | grep -E "^test (.*(FAILED|a_wait_that|a_background|hurr|failed_save))|test result: F|panicked|left:|right:|^error" | head -30; echo "STEP $1 ${PIPESTATUS[0]}"; }
t now
cargo clippy -p ardia-platform -p ardia-state --all-targets -- -D warnings 2>&1 | grep -E "^(error|warning)|-->" | head; echo "STEP clippy ${PIPESTATUS[0]}"
sed -i 's/\r$//' crates/ardia-platform/src/windows/mod.rs; python lab/before.py || exit 1
for i in 1 2 3; do cargo test -p ardia-platform --lib a_wait_that_starts 2>&1 | grep -E "^test a|^test n|turn|test result"; done; echo "STEP before ${PIPESTATUS[0]}"
