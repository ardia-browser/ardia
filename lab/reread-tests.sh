set -uo pipefail
. scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
run() { cargo test --locked -p ardia-app --lib -- page_theme internal_page new_tab_home reconcile events_pump > /tmp/$1 2>&1; echo "STEP $1 $?"; grep -aE "^error|FAILED|^test result|held clock|left:|right:" /tmp/$1 | head -12; grep -aA12 "^error\[" /tmp/$1 | head -30; }
run with
python3 - <<'P'
p='crates/ardia-app/src/page_theme.rs'; s=open(p).read(); o='let covered = self.internal_page_of(&state_tab).is_some();'
assert s.count(o)==1; open(p,'w').write(s.replace(o,'let covered = false;')); print('STEP fix removed')
P
run uncovered
exit 0
