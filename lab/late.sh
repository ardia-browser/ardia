set -uo pipefail
. scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
t() { cargo test --locked -p ardia-app --lib -- says_yes_late pages_that_close_together silent_page_lives agreed 2>&1 | grep -aE "^test |^error|panicked|against|agreed closes" | sed "s/^/RESULT $1 /;s/ ok$/ passed/" | cut -c1-240 | head -30; }
t new
python3 - <<'P'
p='crates/ardia-app/src/coordinator/leaving.rs'; s=open(p).read(); a='app.page_leaves(page.page, page.document);'; assert s.count(a)==1
open(p,'w').write(s.replace(a,'app.page_leaves(page.page, None);'))
P
t late-yes-lost
git checkout -q -- crates/ardia-app/src/coordinator/leaving.rs
python3 - <<'P'
p='crates/ardia-app/src/control_ops/windows/leaving.rs'; s=open(p).read(); a='said_yes: said_yes.contains(&asked.page),'; assert s.count(a)==1
open(p,'w').write(s.replace(a,'said_yes: true,'))
P
t silence-as-yes
exit 0
