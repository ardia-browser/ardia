set -uo pipefail
. scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
show() { grep -aE "^error|^  *-->|FAILED|failed|panicked|^test result|open_pages" "$1" | head -"${2:-40}"; }
if [ "$1" = lint ]; then cargo clippy --locked --all-targets -p ardia-app -- -D warnings > /tmp/cl 2>&1; echo "STEP clippy $?"; show /tmp/cl; exit 0; fi
cargo test --locked -p ardia-app --lib peek_links > /tmp/t 2>&1; echo "STEP with $?"; show /tmp/t
sed -i 's/        self.tell_open_pages_link_keys(&state, engine.as_ref());//' crates/ardia-app/src/reconcile.rs
cargo test --locked -p ardia-app --lib peek_links > /tmp/u 2>&1; echo "STEP without $?"; show /tmp/u
exit 0
