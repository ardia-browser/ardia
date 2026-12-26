#!/usr/bin/env bash
set -uo pipefail
bad=0
cargo clippy --locked -p ardia-mobile-store -p ardia-mobile --all-targets -- -D warnings > clippy.log 2>&1 && echo "clippy clean" || { bad=1; grep -E "^(error|warning)" -A12 clippy.log | head -60; }
cargo test --locked -p ardia-mobile-store -p ardia-mobile > all.log 2>&1 || bad=1
grep -a -E "test result|FAILED|panicked|^error|bytes_nobody|pages_wait|a_visit_that_moves" all.log
G=crates/ardia-mobile-store/src/gone_pages.rs; cp $G keep.rs
sed -i 's/let one_state = conn.unchecked_transaction()?;/let one_state = conn;/; s/drop(one_state);/let _ = one_state;/' $G
cargo test --locked -p ardia-mobile-store --test integration a_visit_that_moves > out.log 2>&1; cp keep.rs $G
grep -a -E "^test .*(ok|FAILED)$|^error" out.log | sed 's/^/without one state: /'
[ $bad = 0 ] && echo "ALL AS EXPECTED"
exit $bad
