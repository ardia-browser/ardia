set -uo pipefail
echo "STEP start $(uname -s)"
if [ "$(uname -s)" = Linux ]; then
  bash scripts/linux/apt-install.sh libglib2.0-dev libdbus-1-dev > /tmp/apt 2>&1; echo "STEP apt $?"
  (cd engine/ardiacore-linux/tests && for t in test_app_host test_page_shortcuts test_extension_keybindings; do python3 -m unittest $t > /tmp/$t 2>&1; echo "STEP $t $?"; grep -aE "Error|FAILED" /tmp/$t | head -4; done)
  . scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
  cargo test --locked -p ardia-ui --lib extension_shortcut_keys 2>&1 | grep -aE "^test |^error" ; cargo test --locked -p ardia-engine --lib offered_to_the_extensions 2>&1 | grep -aE "^test |^error|panicked"; cargo test --locked -p gpui --lib native_key 2>&1 | grep -aE "^test |^error"
fi
GPUI_CHECKS_HERE=1 bash scripts/gpui-checks.sh --crates ardia-app,ardia-ui,ardia-engine check clippy > ck.log 2>&1; echo "STEP checks $?"; sed 's/\x1b\[[0-9;]*m//g' ck.log | grep -aE -A7 "^error" | head -70; tail -2 ck.log; echo "STEP end"
exit 0
