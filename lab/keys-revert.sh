set -uo pipefail
. scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
run() { cargo test -p ardia-ui --lib -- $2 2>&1 | grep -aE "^test |panicked|keeps the keys|^error|test result" | sed "s/^/RESULT $1 /" | grep -v "\.\.\. ok"; }
run with "minimal_new_tab page_focus_after_commit tab_switcher"
sed -i '/self.keep_keys_off_an_extension_new_tab(window, cx);/d' crates/ardia-ui/src/window/browser_window/key_follow.rs
run without minimal_new_tab
exit 0
