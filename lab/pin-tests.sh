set -uo pipefail
cargo test -p ardia-state --no-fail-fast > t.log 2>&1; echo "STEP with $?"; grep -E "^test .*(FAILED|blank_pin_on_screen)|panicked|^error|shows an empty|^test result: F|^  *(left|right):" t.log | sort | uniq -c | sort -rn | head -60; grep -A14 "^error" t.log | head -50
cargo clippy -p ardia-state --all-targets -- -D warnings > c.log 2>&1; echo "STEP clippy $?"; grep -E "^(error|warning)" -A8 c.log | head -40
python3 - <<'P'
p='crates/ardia-state/src/pin_share.rs'; t=open(p).read(); a='pictures_of_pages_elsewhere(owned.as_ref().unwrap_or(next)).or(owned)'; assert t.count(a)==1
open(p,'w').write(t.replace(a,'pictures_of_pages_elsewhere(owned.as_ref().unwrap_or(next)).filter(|_| false).or(owned)'))
P
cargo test -p ardia-state --no-fail-fast 2>&1 | grep -E "^test .*FAILED|^error|shows an empty" | sort | uniq -c | sort -rn | head -40; echo "STEP without done"; rm -f t.log c.log
