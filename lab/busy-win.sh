set -uo pipefail
cp lab/busy.rs crates/ardia-state/tests/busy.rs; mkdir -p target/busy
make() { cargo test --release -p ardia-state --test busy --no-run --message-format=json 2> "target/busy/$1.log" | grep -oE '"executable":"[^"]+busy[^"]*"' | tail -1 | cut -d'"' -f4 | sed 's/\\\\/\//g' > target/busy/$1.path; cp "$(cat target/busy/$1.path)" target/busy/$1.exe || { tail -20 "target/busy/$1.log"; exit 1; }; }
make fixed; git apply -R --ignore-whitespace lab/fix.patch || exit 1; make base; sha256sum target/busy/*.exe | cut -c1-90; echo "STEP cpus $(nproc)"
for load in 1 2; do pids=(); for _ in $(seq $(($(nproc) * load))); do python -c "while True: pass" & pids+=($!); done; sleep 2
  for round in 1 2 3 4; do for tabs in 5 300; do for side in $([ $((round % 2)) = 1 ] && echo base fixed || echo fixed base); do SIDE=$side LOAD=$load TABS=$tabs TRIES=100 timeout 400 target/busy/$side.exe --nocapture 2>&1 | grep -aE "^BUSY|panicked"; done; done; done
  kill "${pids[@]}"; sleep 1; done
exit 0
