set -uo pipefail
cargo test -p ardia-platform -p ardia-state > t.log 2>&1; echo "STEP tests $?"; grep -E "^test (native|scheduling|store::flush).* \.\.\. |FAILED|panicked|^error|^test result" t.log | head -50; rm -f t.log
cargo clippy -p ardia-platform -p ardia-state --all-targets -- -D warnings 2>&1 | grep -E "^(error|warning)|-->" | head -20; echo "STEP clippy ${PIPESTATUS[0]}"
