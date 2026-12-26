#!/usr/bin/env bash
n=0; for t in scripts/gpui-invariants.test.mjs apps/browser/src/conventions.test.mjs scripts/parity-check.test.mjs; do n=$((n+1)); (node --test $t > /tmp/q$n.log 2>&1 && touch /tmp/q$n.ok) & done; wait
cargo test -p ardia-sync --lib -- --nocapture --test-threads=1 idle_pages 2>&1 | grep -E 'new files per|panicked|left:|right:|^test result|^error'
echo "== counter-checks"; python3 win-check/storm-counter.py; a=$?
echo "== whole crate"; cargo test -p ardia-sync 2>&1 | grep -E '^test result|FAILED|panicked|^error' | head -40; b=${PIPESTATUS[0]}
echo "== clippy"; cargo clippy -p ardia-sync --all-targets -- -D warnings 2>&1 | grep -E '^(error|warning)|-->' | head -20; c=${PIPESTATUS[0]}
echo "== app sync tests"; cargo test -p ardia-app --lib sync_engine 2>&1 | grep -E '^test result|FAILED|panicked|^error' | head -20; d=${PIPESTATUS[0]}
e=0; wait; for n in 1 2 3; do [ -e /tmp/q$n.ok ] || { e=1; echo "quick check failed: $n"; grep -E "exceeds|AssertionError|^not ok" /tmp/q$n.log | head; }; done
rustfmt --check --edition 2024 --config skip_children=true crates/ardia-sync/src/idle_pages_tests.rs crates/ardia-sync/src/adapters/pinned/{told_pages,told_pages_tests,mod,extract,open_tabs}.rs || e=1
echo "results: counter=$a crate=$b clippy=$c app=$d quick=$e"; exit $((a+b+c+d+e))
