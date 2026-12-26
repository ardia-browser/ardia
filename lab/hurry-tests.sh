set -uo pipefail
f=crates/ardia-state/src/store/flush.rs
t() { cargo test -p ardia-platform -p ardia-state --lib -- "$@" 2>&1 | grep -E "^test |test result|panicked|^error|waits without|stays hurried" | grep -vE "\.\.\. ignored" | tail -40; echo "STEP $label ${PIPESTATUS[0]}"; }
label=with-fix t scheduling windows_backend a_background_thread the_system_accepts every_wait_for_the_writer a_failed_save session_saves fence_tests
label=whole; cargo test -p ardia-platform -p ardia-state > whole.log 2>&1; echo "STEP whole $?"; grep -E "^test result|FAILED|panicked|^error" whole.log | head -30; rm -f whole.log
sed -i.bak 's/let _hurried = self.persister.as_ref().map(BackgroundThread::hurried);//' $f; cmp -s $f $f.bak && echo "STEP the change is still there"
label=without-fix t every_wait_for_the_writer
mv $f.bak $f
cargo clippy -p ardia-platform -p ardia-state --all-targets -- -D warnings 2>&1 | grep -E "^(error|warning)|-->" | head -20; echo "STEP clippy ${PIPESTATUS[0]}"
