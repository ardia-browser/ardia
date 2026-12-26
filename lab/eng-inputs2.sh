set -uo pipefail
t() { python3 -m unittest discover -s scripts/windows/engine/tests -p "$1" > /tmp/$1.log 2>&1; echo "STEP $1 $?"; grep -E "^(OK|FAILED|Ran|FAIL|ERROR)|error:" /tmp/$1.log | sed 's/^/RESULT /' | head -8; }
t test_extension_action_shortcuts.py & t test_native_hosts.py & t test_test_log.py &
(python3 scripts/engine/series-zero-fuzz.py --platform all > /tmp/s.log 2>&1; echo "STEP series $?"; tail -2 /tmp/s.log | sed 's/^/RESULT /') &
(python3 scripts/windows/engine/desktop_parity_test.py > /tmp/p.log 2>&1; echo "STEP desktop parity $?"; tail -3 /tmp/p.log | sed 's/^/RESULT /') &
(python3 -m unittest discover -s engine/ardiacore-linux/tests -p "test_*.py" > /tmp/lx.log 2>&1; echo "STEP linux engine tests $?"; grep -E "^(OK|FAILED|Ran|FAIL|ERROR)" /tmp/lx.log | sed 's/^/RESULT /' | head -12) &
(node --test scripts/engine/op-coverage.test.mjs > /tmp/oc.log 2>&1; echo "STEP op coverage $?"; grep -E "^✖|ℹ (pass|fail)" /tmp/oc.log | sed 's/^/RESULT /' | head -6) &
(. scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo; cargo test --locked -p ardia-engine --lib > /tmp/ae.log 2>&1; echo "STEP ardia-engine tests $?"; grep -aE "^test result|FAILED|^error" -A4 /tmp/ae.log | sed 's/^/RESULT /' | head -12; scripts/gpui-checks.sh --crates ardia-engine,ardia-app clippy > /tmp/cl.log 2>&1; echo "STEP clippy $?"; grep -aE -A8 "^error" /tmp/cl.log | sed 's/^/RESULT /' | head -20) &
wait
for p in linux win mac; do echo "RESULT key $p $(bash engine/engine-key.sh --platform $p HEAD 2>/dev/null | cut -c1-12)"; done
exit 0
