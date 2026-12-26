#!/usr/bin/env bash
echo "== clippy"; cargo clippy -p ardia-sync --all-targets -- -D warnings 2>&1 | grep -E '^(error|warning)|-->' | head -20; c=${PIPESTATUS[0]}
echo "== whole crate"; cargo test -p ardia-sync 2>&1 | grep -E '^test result|FAILED|panicked|^error' | head -40; b=${PIPESTATUS[0]}
echo "results: crate=$b clippy=$c"; exit $((b+c))
