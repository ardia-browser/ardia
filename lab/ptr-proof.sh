set -uo pipefail
. scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
F=crates/ardia-fs/src/beneath/swap_wait.rs
name=plugins::programs::tests::concurrent_readers_always_find_the_launcher_and_both_version_pointers
build() { cargo test --locked -p ardia-app --lib --no-run > /tmp/b.log 2>&1; echo "STEP build $1 $?"; grep -aE -A9 "^error" /tmp/b.log | head -40; bin=$(grep -aoE 'target[^ )]*ardia_app-[0-9a-f]+\.exe' /tmp/b.log | tail -1 | tr '\\' '/'); cp "$bin" "/tmp/$1.exe"; }
fstests() { cargo test --locked -p ardia-fs --lib 2>&1 | grep -aE "FAILED|^test result|^error|panicked|swap_wait" | sed "s/^/RESULT fs $1 /;s/ ok$/ passed/" | head -20; }
fstests after; cargo test --locked -p ardia-app --lib -- plugins::programs plugins::os_fs 2>&1 | grep -aE "FAILED|^test result|^error|panicked|held_for_a" | sed "s/^/RESULT app after /;s/ ok$/ passed/" | head -20; build after
cp $F /tmp/new.rs; sed -i 's/        let names = self.names()?;/        return Ok(false);\n        #[allow(unreachable_code)]\n        let names = self.names()?;/' $F; git diff --stat -- $F
fstests before; build before; cp /tmp/new.rs $F
load() { for w in 1 2 3 4; do ( ok=0; bad=0; for n in $(seq 1 25); do if "/tmp/$1.exe" --exact $name > "/tmp/o$w" 2>&1; then ok=$((ok+1)); else bad=$((bad+1)); cp "/tmp/o$w" "/tmp/bad-$1"; fi; done; echo "RESULT $1 process $w: $ok passed, $bad failed" ) & done; wait; [ -f "/tmp/bad-$1" ] && grep -a "vanished\|missing\|panicked\|swapped" "/tmp/bad-$1" | head -3 | sed 's/^/RESULT   /'; }
cd crates/ardia-app
load before; load after; load after; load after
exit 0
