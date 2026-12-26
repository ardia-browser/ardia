set -uo pipefail
. scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
t() { cargo test --locked -p ardia-omnibox -p ardia-mobile "$@" 2>&1 | grep -aE "^test result|FAILED|failed|panicked|error(\[|:)" | head -30; echo "STEP $label ${PIPESTATUS[0]}"; }
label=with; t
cargo clippy --locked --all-targets -p ardia-omnibox -p ardia-mobile -- -D warnings > /tmp/clippy.log 2>&1; c=$?; [ $c = 0 ] || tail -30 /tmp/clippy.log; echo "STEP clippy $c"
sed -i 's/let text = text_to_suggest_for(&query)?;/let text = query.as_str();/; s/, text_to_suggest_for}/}/' crates/ardia-mobile/src/omnibox.rs; git diff --stat
label=without; t the_omnibox_finds_open_tabs_and_history
exit 0
