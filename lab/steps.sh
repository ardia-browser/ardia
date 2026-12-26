set -uo pipefail
out=$PWD/target/film; mkdir -p "$out"
show() { grep -E "^test result|FAILED|panicked|^error" -A3 "$1" | head -"${2:-14}" | cut -c1-300 | sed 's/^/cases /'; }
cargo fmt --all -- --check > "$out/fmt.txt" 2>&1; echo "cases fmt $?"; head -20 "$out/fmt.txt" | sed 's/^/cases /'
node scripts/gpui-invariants.test.mjs > "$out/inv.txt" 2>&1; echo "cases invariants $?"; grep -E "exceeds|not ok|AssertionError" "$out/inv.txt" | head -5 | sed 's/^/cases /'
node apps/browser/src/conventions.test.mjs > "$out/conv.txt" 2>&1; echo "cases conventions $?"; tail -4 "$out/conv.txt" | sed 's/^/cases /'
build() { cargo test --locked --no-run -p ardia-ui -p ardia-app --lib > "$out/build-$1.txt" 2>&1; r=$?; echo "built $1 $r"; [ $r = 0 ] || { grep -E "^error" -A9 "$out/build-$1.txt" | sed 's/^/cases /' | head -50; exit 1; }
for c in ardia_ui ardia_app; do cp "$(grep -oE "/[^ )]*/$c-[0-9a-f]+" "$out/build-$1.txt" | tail -1)" "/tmp/$c-$1"; done; }
run() { (cd "crates/$1" && "/tmp/$2-$3" "${@:5}" > "$out/$4.txt" 2>&1); echo "cases $4 exit $?"; show "$out/$4.txt" 24; }
build new
run ardia-ui ardia_ui new ui-new settings_without_a_window
run ardia-app ardia_app new app-new menu_bridge
run ardia-ui ardia_ui new ui-settings settings
run ardia-ui ardia_ui new ui-routes command_routes
git apply lab/old.patch || { echo "cases old patch failed"; exit 1; }
build old
run ardia-ui ardia_ui old ui-old settings_without_a_window
run ardia-app ardia_app old app-old no_browser_window_is_left
run ardia-app ardia_app old app-old2 the_commands_said_to_run
git apply -R lab/old.patch
cargo clippy --locked -p ardia-ui -p ardia-app --all-targets -- -D warnings > "$out/clippy.txt" 2>&1; echo "cases clippy $?"; grep -E "^(error|warning)" -A6 "$out/clippy.txt" | head -20 | sed 's/^/cases /'
exit 0
