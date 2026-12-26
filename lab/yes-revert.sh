set -uo pipefail
. scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
python3 - <<'P'
p='crates/ardia-app/src/leaving_pages.rs'; s=open(p).read(); a='engine.close_agreed(page, document)'; assert s.count(a)==1
open(p,'w').write(s.replace(a,'{ let _ = document; engine.close_now(page) }'))
P
cargo test --locked -p ardia-app --lib -- agreed late_download started_while 2>&1 | grep -aE "^test |^error|panicked" | sed "s/^/RESULT old /;s/ ok$/ passed/" | head -20
exit 0
