#!/usr/bin/env bash
export CARGO_TERM_COLOR=never
echo "== lint patterns"; scripts/lint-patterns.sh > /tmp/lint.log 2>&1; a=$?; grep -A2 '^error' /tmp/lint.log | head -20; tail -1 /tmp/lint.log | cut -c1-120
echo "== clocks"; cargo test --locked -p ardia-sync-merge --lib clocks 2>&1 | grep -E '^test |panicked|^error'; b=${PIPESTATUS[0]}
echo "== clippy"; cargo clippy --locked -p ardia-sync-merge --all-targets -- -D warnings 2>&1 | grep -E '^(error|warning)|-->'; c=${PIPESTATUS[0]}
echo "results: lint=$a clocks=$b clippy=$c"; exit $((a+b+c))
