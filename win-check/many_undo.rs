use ardia_state::sync_engine::scope::{LogFile, Op, ScopeOptions, ScopeState, log_payload};
use ardia_state::sync_engine::{Clock, format_hlc, pull};
use serde_json::json;

use super::*;
use crate::sync_folder::{FolderPatience, SyncFolder};

const NOW: i64 = 1_790_000_000_000;

fn keys() -> u64 {
    std::env::var("KEYS").unwrap().parse().unwrap()
}

fn now() -> i64 {
    NOW
}

fn most_memory_mib() -> i64 {
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) };
    let unit = if cfg!(target_os = "macos") { 1024 * 1024 } else { 1024 };
    usage.ru_maxrss as i64 / unit
}

fn vault(dir: &Path) -> Vault {
    Vault::new(dir, Arc::new(SyncKeys::new(&[7u8; 32])), Arc::new(PlainFolders))
}

#[test]
fn write_the_backlog() {
    let dir = PathBuf::from(std::env::var("BACKLOG").unwrap());
    let vault = vault(&dir);
    vault.create_chain().unwrap();
    for seq in 1..=5_000_u64 {
        let op = Op {
            k: format!("kv:{}", seq % keys()),
            h: format_hlc(NOW - 10_000 + seq as i64, 0, "A"),
            v: json!("x".repeat(60_000)),
        };
        let log = LogFile {
            v: 1,
            kind: "log".into(),
            device: "A".into(),
            seq,
            at: NOW,
            ops: vec![op],
        };
        vault.write("app", &log_payload(&log)).unwrap();
    }
}

fn measure(name: &str, mut state: ScopeState, records: usize) {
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
