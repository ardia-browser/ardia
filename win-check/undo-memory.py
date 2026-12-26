p = "crates/ardia-sync-merge/src/scope/interrupted_tests.rs"
t = open(p).read()
a = t.index("\n        let next = Device::new().clock;")
b = t.index("    }\n}\n", a)
open(p, "w").write(t[:a] + t[b:])
q = "crates/ardia-sync-merge/src/scope/parts_tests.rs"
t = open(q).read()
assert t.count("    pub(super) clock: Hlc,") == 1
open(q, "w").write(t.replace("    pub(super) clock: Hlc,", "    clock: Hlc,"))

t = open("win-check/many_parts.rs").read()
i = t.index("#[test]\nfn measure_the_backlog() {")
t = t[:i] + '''fn measure(name: &str, mut state: ScopeState, records: usize) {
    let dir = PathBuf::from(std::env::var("BACKLOG").unwrap());
    let folder = SyncFolder::new(vault(&dir), &FolderPatience::new(Arc::default()));
    let mut clock = Clock::with_now("ME", None, now);
    let before = most_memory_mib();
    let began = std::time::Instant::now();
    let options = ScopeOptions::default();
    pull(&mut state, &folder, "app", &mut clock, NOW, &options).unwrap();
    let took = began.elapsed();
    assert_eq!((state.files.len(), state.records.len()), (5_000, records));
    println!("MEASURED {name}: most memory {} MiB (state before: {before} MiB), {took:?}", most_memory_mib());
}

#[test]
fn measure_the_backlog() {
    measure("5000 new files, empty state", ScopeState::default(), 100);
}

#[test]
fn measure_replacing_everything() {
    let mut state = ScopeState::default();
    for n in 0..2_000 {
        let record = ardia_state::sync_engine::SyncRecord {
            h: format_hlc(NOW - 90_000_000, n as u64, "B"),
            v: json!("y".repeat(60_000)),
            o: ("B".into(), n as u64 + 1),
        };
        state.put_record(&format!("kv:{n}"), record);
    }
    measure("5000 new files that replace all 2000 values", state, 2_000);
}
'''
t = t.replace('k: format!("kv:{}", seq % 100),', 'k: format!("kv:{}", seq % keys()),')
t = t.replace("fn now() -> i64 {", 'fn keys() -> u64 {\n    std::env::var("KEYS").unwrap().parse().unwrap()\n}\n\nfn now() -> i64 {', 1)
open("win-check/many_undo.rs", "w").write(t)

open("win-check/undo-memory.sh", "w").write(r'''#!/usr/bin/env bash
set -euo pipefail
P=crates/ardia-sync/src/vault/mod.rs
export CARGO_PROFILE_TEST_OPT_LEVEL=2 CARGO_PROFILE_DEV_OPT_LEVEL=2 CARGO_INCREMENTAL=0
FEW=$(mktemp -d); MANY=$(mktemp -d)
measure() {
  cp win-check/many_undo.rs crates/ardia-sync/src/vault/many_undo.rs
  printf '\n#[cfg(test)]\nmod many_undo;\n' >> $P
  cargo test --locked -p ardia-sync --lib --no-run > build.log 2>&1 || { grep -aE "^error" -A12 build.log | head -60; exit 1; }
  if [ -z "$(ls -A "$FEW")" ]; then
    BACKLOG=$FEW KEYS=100 cargo test --locked -p ardia-sync --lib write_the_backlog > /dev/null 2>&1
    BACKLOG=$MANY KEYS=2000 cargo test --locked -p ardia-sync --lib write_the_backlog > /dev/null 2>&1
  fi
  for n in 1 2 3; do
    BACKLOG=$FEW KEYS=100 cargo test --locked -p ardia-sync --lib measure_the_backlog -- --nocapture 2>&1 | grep -aoE "MEASURED.*|panicked.*" | sed "s/^/$1, run $n: /"
    BACKLOG=$MANY KEYS=2000 cargo test --locked -p ardia-sync --lib measure_replacing_everything -- --nocapture 2>&1 | grep -aoE "MEASURED.*|panicked.*" | sed "s/^/$1, run $n: /"
  done
}
other() { rm -rf "${PWD:?}/crates/ardia-sync" "${PWD:?}/crates/ardia-sync-merge"; tar -xzf "win-check/$1.tgz"; }
echo "== by name"
measure "with the undo list"
other parts-16897; measure "#16897"
other before-parts; measure "before #16897"
echo "ALL AS EXPECTED"
''')
