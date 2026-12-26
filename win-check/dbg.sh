#!/usr/bin/env bash
python3 win-check/storm-counter.py; c=$?
python3 win-check/dbg.py
run() { cargo test -p ardia-sync --lib -- --nocapture --test-threads=1 dbg_two_windows 2>&1 | grep -E 'DBG|^test |^error' ; }
echo "== with the fix"; run
sed -i 's/let answered = told.page == \*here || here.url != shared.url;/return Next::Goes; #[allow(unreachable_code)] let answered = true;/' crates/ardia-sync/src/adapters/pinned/told_pages.rs
echo "== without the fix"; run
exit $c
