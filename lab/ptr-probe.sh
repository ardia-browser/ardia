set -uo pipefail
. scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
cat >> crates/ardia-fs/src/beneath_windows.rs <<'R'

#[cfg(test)]
mod ptr_probe {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

    #[test]
    fn ptr_probe() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let folder = Folder::open(&root).unwrap();
        folder.replace("current", b"1.0.0\r\n").unwrap();
        let seen: Mutex<BTreeMap<String, u64>> = Mutex::default();
        let (going, reads) = (AtomicBool::new(true), AtomicU64::new(0));
        let note = |what: String| *seen.lock().unwrap().entry(what).or_default() += 1;
        let limit = std::time::Instant::now() + std::time::Duration::from_secs(40);
        let mut swaps = 0u64;
        std::thread::scope(|scope| {
            for _ in 0..6 {
                scope.spawn(|| {
                    while going.load(Ordering::Acquire) {
                        reads.fetch_add(1, Ordering::Relaxed);
                        let opened = match Folder::open(&root) {
                            Ok(opened) => opened,
                            Err(e) => {
                                note(format!("folder {:?} {e}", e.raw_os_error()));
                                continue;
                            }
                        };
                        let file = match opened.open_entry_raw("current", fs::FILE_GENERIC_READ, nt::FILE_OPEN, nt::FILE_NON_DIRECTORY_FILE) {
                            Ok(file) => file,
                            Err(e) => {
                                let again = (0..50).position(|_| opened.open_entry_raw("current", fs::FILE_GENERIC_READ, nt::FILE_OPEN, nt::FILE_NON_DIRECTORY_FILE).is_ok());
                                note(format!("open {:?} {e} kind {:?}", e.raw_os_error(), e.kind()));
                                note(format!("open again after {}", again.map_or("over 50".into(), |n| n.to_string())));
                                continue;
                            }
                        };
                        if let Err(e) = checked_file(file.try_clone().unwrap()) {
                            note(format!("checked {:?} {e}", e.raw_os_error()));
                            continue;
                        }
                        match contents(file, 4096) {
                            Ok(bytes) if bytes == b"1.0.0\r\n" || bytes == b"2.0.0\r\n" => {}
                            Ok(bytes) => note(format!("content {bytes:?}")),
                            Err(e) => note(format!("read {:?} {e}", e.raw_os_error())),
                        }
                    }
                });
            }
            while std::time::Instant::now() < limit {
                let text: &[u8] = if swaps % 2 == 0 { b"2.0.0\r\n" } else { b"1.0.0\r\n" };
                if let Err(e) = folder.replace("current", text) {
                    note(format!("SWAP {:?} {e}", e.raw_os_error()));
                }
                swaps += 1;
            }
            going.store(false, Ordering::Release);
        });
        println!("RESULT swaps {swaps} reads {}", reads.load(Ordering::Relaxed));
        for (what, n) in seen.lock().unwrap().iter() {
            println!("RESULT {n} x {what}");
        }
    }
}
R
cargo test --locked -p ardia-fs --lib --no-run > /tmp/b.log 2>&1; echo "STEP build $?"; grep -aE -A9 "^error" /tmp/b.log | head -40
for load in 0 8; do for n in $(seq 1 $load); do (timeout 60 sh -c 'while :; do :; done') & done; echo "STEP with $load busy processes, $(nproc) cores"; cargo test --locked -p ardia-fs --lib ptr_probe -- --nocapture 2>&1 | grep -aE "^RESULT|test result|panicked"; wait; done
exit 0
