#!/usr/bin/env bash
export CARGO_TERM_COLOR=never
show() { grep -E '^test result|FAILED|panicked|left:|right:|^error|^ *-->' | head -40; }
echo "== clippy"; cargo clippy --locked -p ardia-sync-merge --all-targets -- -D warnings 2>&1 | show; a=${PIPESTATUS[0]}
echo "== merge"; cargo test --locked -p ardia-sync-merge 2>&1 | show; b=${PIPESTATUS[0]}
if [ "$1" = all ]; then
  echo "== ardia-sync, phones"; cargo test -p ardia-sync -p ardia-mobile-sync 2>&1 | show; c=${PIPESTATUS[0]}
  echo "== ardia-state sync tests"; cargo test -p ardia-state --test integration sync_ 2>&1 | show; d=${PIPESTATUS[0]}
  python3 win-check/clock-counter.py; e=$?
fi
echo "results: clippy=$a merge=$b rest=$c state=$d counter=$e"; exit $((a+b+c+d+e))
