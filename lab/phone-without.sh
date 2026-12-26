set -uo pipefail
. scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
one() { cargo test --locked -p ardia-mobile --lib the_omnibox_finds_open_tabs_and_history 2>&1 | grep -aE "^test |left:|right:|panicked|router|error(\[|:)"; echo "STEP $1 ${PIPESTATUS[0]}"; }
one with
sed -i 's/let text = text_to_suggest_for(&query)?;/let text = query.as_str();/; s/, text_to_suggest_for}/}/' crates/ardia-mobile/src/omnibox.rs; git diff --stat
one without
exit 0
