set -uo pipefail
. scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
scripts/gpui-checks.sh --crates ardia-app clippy > /tmp/l.log 2>&1; echo "STEP clippy $?"; grep -aE -A9 "^error" /tmp/l.log | head -60; grep -a "missing documentation" -A3 /tmp/l.log | grep -a "window.rs\|platform.rs" | head
python3 - <<'Q'
p='crates/ardia-app/src/control_ops/windows/leaving.rs'; s=open(p).read(); a='        if staying.is_empty() {'; assert s.count(a)==1
open(p,'w').write(s.replace(a,'        if staying.len() < 99 {'))
Q
cargo test --locked -p ardia-app --lib -- no_silent_page_ends 2>&1 | grep -aE '^test |^error|panicked' | sed 's/^/RESULT old staying /;s/ ok$/ passed/' | head -5
cp lab/old/leaving3.rs.txt crates/ardia-app/src/control_ops/windows/leaving.rs
cargo test --locked -p ardia-app --lib -- then_opened_another 2>&1 | grep -aE "^test |^error|panicked" | sed "s/^/RESULT old /;s/ ok$/ passed/" | head
exit 0
