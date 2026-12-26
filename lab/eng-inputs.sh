set -uo pipefail
t() { python3 -m unittest discover -s scripts/windows/engine/tests -p "$1" > /tmp/$1.log 2>&1; echo "STEP $1 $?"; grep -E "^(OK|FAILED|Ran|FAIL|ERROR)|error:" /tmp/$1.log | sed 's/^/RESULT /' | head -8; }
t test_extension_action_shortcuts.py & t test_win_ends_at_once.py & t test_native_hosts.py & t test_test_log.py &
(python3 scripts/engine/series-zero-fuzz.py --platform all > /tmp/s.log 2>&1; echo "STEP series $?"; tail -2 /tmp/s.log | sed 's/^/RESULT /') &
(python3 scripts/windows/engine/desktop_parity_test.py > /tmp/p.log 2>&1; echo "STEP desktop parity $?"; tail -3 /tmp/p.log | sed 's/^/RESULT /') &
wait
for p in linux win mac; do echo "RESULT key $p $(bash engine/engine-key.sh --platform $p HEAD 2>/dev/null | cut -c1-12)"; done
exit 0
