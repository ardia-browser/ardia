set -uo pipefail
. scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
run() { cargo test --locked -p ardia-app --lib -- page_theme internal_page new_tab_home reconcile > /tmp/$1 2>&1; echo "STEP $1 $?"; grep -aE "^error|FAILED|^test result" /tmp/$1 | head -14; grep -aA12 "^error\[" /tmp/$1 | head -30; }
run with
cp crates/ardia-app/src/internal_pages.rs /tmp/ip; sed -i 's/self.uncover_page_theme(tab);//' crates/ardia-app/src/internal_pages.rs; run noreturn; cp /tmp/ip crates/ardia-app/src/internal_pages.rs
sed -i 's/if !theme.finish_reading(generation) || !theme.picture_shown/theme.picture_reading = None; if !theme.picture_shown/; s/let ours = self.picture_reading == Some(generation);/let ours = true;/' crates/ardia-app/src/page_theme.rs; run anyread
exit 0
