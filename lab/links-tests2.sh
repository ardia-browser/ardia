set -uo pipefail
. scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
show() { grep -aE "^error|^  *-->|FAILED|failed|panicked|^test result|open_pages" "$1" | head -"${2:-40}"; grep -aA12 "^error\[" "$1" | head -40; }
if [ "$1" = lint ]; then cargo clippy --locked --all-targets -p ardia-app -- -D warnings > /tmp/cl 2>&1; echo "STEP clippy $?"; show /tmp/cl; exit 0; fi
cargo test --locked -p ardia-app --lib peek_links > /tmp/t 2>&1; echo "STEP with $?"; show /tmp/t
python3 - <<'P'
p='crates/ardia-app/src/peek_links/open_pages.rs'; s=open(p).read(); o='known.left_window = matches!(event, EngineEvent::TabRemoved { .. });'; assert s.count(o)==1
open(p,'w').write(s.replace(o,'known.told = None; known.frames.clear();'))
P
cargo test --locked -p ardia-app --lib peek_links > /tmp/u 2>&1; echo "STEP without $?"; show /tmp/u
exit 0
