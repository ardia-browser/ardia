set -uo pipefail
out=$PWD/target/closetests; mkdir -p "$out"; [ -f scripts/lib/cargo-path.sh ] && { . scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo; }
show() { grep -aE "^test result|^error|FAILED|panicked|^warning: unused" "$out/$1.log" | sort | uniq -c | head -40; grep -aE -A9 "^error" "$out/$1.log" | head -70; }
case $1 in
  app) cargo test --locked -p ardia-app --lib > "$out/a.log" 2>&1; echo "STEP app tests $?"; show a; grep -aE "close_warnings::platform|doorbell::prompt" "$out/a.log" | head -50;;
  gpui) cargo test --locked -p gpui --lib window > "$out/g.log" 2>&1; echo "STEP gpui tests $?"; show g;;
  lint) scripts/gpui-checks.sh --crates "$2" clippy > "$out/l.log" 2>&1; echo "STEP clippy $2 $?"; grep -aE -A9 "^(error|warning)" "$out/l.log" | grep -v third_party | head -60;;
  win) cargo test --locked -p gpui_windows -p gpui_platform --features gpui_windows/test-support --lib dialog > "$out/w.log" 2>&1; echo "STEP gpui_windows tests $?"; show w; cargo test --locked -p ardia-app --lib -- close_warnings control_doorbell > "$out/x.log" 2>&1; echo "STEP app tests $?"; show x;;
esac
exit 0
