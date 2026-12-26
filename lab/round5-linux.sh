set -uo pipefail
. scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
bash lab/close-tests.sh app
scripts/gpui-checks.sh --crates ardia-app clippy > /tmp/l.log 2>&1; echo "STEP clippy $?"; grep -aE -A9 "^(error|warning)" /tmp/l.log | head -60
node --test scripts/ci/workflow-paths.test.mjs > /tmp/wp.log 2>&1; echo "STEP workflow-paths $?"; grep -aE "Error|✖" -A3 /tmp/wp.log | head -30
cp lab/old/leaving2.rs.txt crates/ardia-app/src/control_ops/windows/leaving.rs; cp lab/old/closing.rs.txt crates/ardia-app/src/coordinator/closing.rs; cp lab/old/coleaving.rs.txt crates/ardia-app/src/coordinator/leaving.rs
printf '\n#[cfg(test)]\npub(crate) fn ended() -> Vec<u32> {\n    ENDED.with_borrow(Clone::clone)\n}\n' >> crates/ardia-app/src/coordinator/leaving.rs
cargo test --locked -p ardia-app --lib -- silent_page_lives during_a_pages 2>&1 | grep -aE "^test |^error|panicked" | sed "s/^/RESULT old /;s/ ok$/ passed/" | head
exit 0
