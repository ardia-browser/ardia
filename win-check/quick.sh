#!/usr/bin/env bash
T=crates/ardia-sync/src/adapters/pinned/told_pages.rs
run() { cargo test -p ardia-sync --lib -- --nocapture --test-threads=1 idle_pages told_pages 2>&1 | grep -E '^test |panicked|left:|right:|^error|^  *-->' ; }
echo "== with the fix"; run; bash win-check/storm.sh; r=$?; exit $r
