set -uo pipefail
out=$PWD/target/skip; mkdir -p "$out"; . scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
case $1 in
  ui) cargo test --locked -p ardia-ui --lib media > "$out/t.log" 2>&1; echo "STEP ui tests $?"; grep -aE "^test result|FAILED|panicked|^error" "$out/t.log" | head -30; grep -aE "skip::" "$out/t.log";;
  webkit) cargo test --locked -p ardia-webkit --lib > "$out/t.log" 2>&1; echo "STEP webkit tests $?"; grep -aE "^test result|FAILED|panicked|^error|world_script" "$out/t.log" | head -30;;
  lint) scripts/gpui-checks.sh --crates "$2" clippy > "$out/t.log" 2>&1; echo "STEP clippy $2 $?"; grep -aE -A8 "^(error|warning)" "$out/t.log" | head -40;;
  guards) node apps/browser/src/boundaries.test.mjs > "$out/b.log" 2>&1; echo "STEP boundaries $?"; grep -aE "^ℹ (pass|fail)|✖|Error" "$out/b.log" | head; scripts/lint-patterns.sh > "$out/l.log" 2>&1; echo "STEP patterns $?"; tail -8 "$out/l.log";;
esac
exit 0
