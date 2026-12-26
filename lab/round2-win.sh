set -uo pipefail
. scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
F=third_party/gpui/gpui_windows/src/dialog.rs
names="dialog::tests::an_owner_has_a_dialog_from_the_request_until_its_answer_or_withdrawal fast::device_recovery::tests::a_window_gives_up_after_its_failed_recoveries fast::layers::tests::rounded_clip_tests::rounded_overflow_visible_preserves_square_child platform::tests::a_dialog_opened_from_an_owned_window_finds_the_window_behind_it"
stress() {
  cargo test --locked -p gpui_windows -p gpui_platform --features gpui_windows/test-support --lib --no-run > /tmp/b.log 2>&1; echo "STEP build $1 $?"; grep -aE -A9 "^error" /tmp/b.log | head -30
  bin=$(grep -aoE 'target[^ )]*gpui_windows-[0-9a-f]+\.exe' /tmp/b.log | tail -1 | tr '\\' '/')
  ok=0; bad=0; rm -f /tmp/one
  for n in $(seq 1 200); do
    if "$bin" --exact $names --test-threads=1 > /tmp/run.log 2>&1; then ok=$((ok+1)); else bad=$((bad+1)); [ -f /tmp/one ] || cp /tmp/run.log /tmp/one; fi
  done
  echo "RESULT $1: 200 runs, $ok passed, $bad failed"; [ -f /tmp/one ] && grep -av "^$" /tmp/one | head -20 | sed 's/^/RESULT   /'
}
cp $F /tmp/new.rs; cp lab/old/dialog.rs.txt $F; stress before
cp /tmp/new.rs $F; stress after
bash lab/close-tests.sh win
exit 0
