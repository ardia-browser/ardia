set -uo pipefail
. scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
show() { grep -aE "^error|^warning: unused|^  -->|FAILED|failed|panicked|^test result" "$1" | head -"${2:-40}"; }
cargo test --locked -p ardia-ui --lib extension_shortcut_keys > /tmp/ui 2>&1; echo "STEP ui $?"; show /tmp/ui
cargo test --locked -p ardia-engine --lib desktop > /tmp/en 2>&1; echo "STEP engine $?"; show /tmp/en
cargo test --locked -p gpui --lib native_key > /tmp/gp 2>&1; echo "STEP gpui $?"; show /tmp/gp
cargo clippy --locked --all-targets -p ardia-app -p ardia-ui -p ardia-engine -p gpui_linux -- -D warnings > /tmp/cl 2>&1; echo "STEP clippy $?"; show /tmp/cl 60
(cd engine/ardiacore-linux/tests && for t in test_page_shortcuts test_extension_keybindings test_app_host; do python3 -m unittest $t > /tmp/$t 2>&1; echo "STEP $t $?"; grep -aE "Error|FAILED" /tmp/$t | head -5; done)
node --test scripts/engine/op-coverage.test.mjs > /tmp/op 2>&1; echo "STEP ops $?"; grep -aE "✖|not ok|Error:|error:" /tmp/op | head -12
python3 -m unittest discover -s scripts/windows/engine/tests -p test_extension_action_shortcuts.py > /tmp/wt 2>&1; echo "STEP win-test $?"; python3 scripts/windows/engine/check_inputs.py; echo "STEP inputs $?"
sed -i 's/            .on_key_down(cx.listener(Self::unused_key_runs_extension))//' crates/ardia-ui/src/window/browser_window.rs; cargo test --locked -p ardia-ui --lib extension_shortcut_keys > /tmp/un 2>&1; echo "STEP ui without $?"; show /tmp/un 8
exit 0
