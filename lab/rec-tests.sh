set -uo pipefail
t() { python3 -m unittest discover -s engine/patches/build/tests -p test_win_recording_keeps_keys.py 2>&1 | grep -aE "Assertion|^OK|FAILED|error:" | head -4; }
echo "STEP with: $(t)"
P=scripts/windows/engine/patches/chromium-win-hosted-no-browser-shortcuts.patch; cp $P /tmp/p; sed -i 's/if (commands \&\& commands->shortcut_handling_suspended())/if (false \&\& commands)/' $P; cmp -s $P /tmp/p && echo "STEP unchanged"; echo "STEP without: $(t)"; cp /tmp/p $P
sed -i 's/if (commands \&\& commands->shortcut/if (commands->shortcut/' $P; echo "STEP no null check: $(t)"; cp /tmp/p $P
(cd scripts/windows/engine && python3 check_inputs.py; echo "STEP inputs $?") & (python3 scripts/windows/engine/check_inputs_test.py > /tmp/a 2>&1; echo "STEP inputs-test $?") & (python3 scripts/windows/engine/series_win_test.py > /tmp/b 2>&1; echo "STEP series $?") & (python3 -m unittest discover -s engine/patches/build/tests -p 'test_*docs*.py' > /tmp/c 2>&1; echo "STEP docs $?") & (node --test engine/engine-key.test.mjs > /tmp/d 2>&1; echo "STEP key $?") & wait
(timeout 900 python3 scripts/engine/series-zero-fuzz.py --platform all > /tmp/z 2>&1; echo "STEP zero-fuzz $?"; tail -4 /tmp/z)
exit 0
