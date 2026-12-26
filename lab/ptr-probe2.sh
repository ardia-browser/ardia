set -uo pipefail
. scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
cat >> crates/ardia-fs/src/beneath_windows.rs <<'R'

#[cfg(test)]
mod ptr_probe {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::time::{Duration, Instant};

    fn run(label: &str, seconds: u64, swap: impl Fn(&Folder, &[u8]) -> io::Result<()>) {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let folder = Folder::open(&root).unwrap();
        folder.replace("current", b"1.0.0\r\n").unwrap();
        let seen: Mutex<BTreeMap<String, u64>> = Mutex::default();
        let longest = AtomicU64::new(0);
        let slowest = AtomicU64::new(0);
        let (going, reads, swaps) = (AtomicBool::new(true), AtomicU64::new(0), AtomicU64::new(0));
        let note = |what: String| *seen.lock().unwrap().entry(what).or_default() += 1;
        let limit = Instant::now() + Duration::from_secs(seconds);
        std::thread::scope(|scope| {
            for _ in 0..6 {
                scope.spawn(|| {
                    let opened = Folder::open(&root).unwrap();
                    let open = || opened.open_entry_raw("current", fs::FILE_GENERIC_READ, nt::FILE_OPEN, nt::FILE_NON_DIRECTORY_FILE);
                    while going.load(Ordering::Acquire) {
                        reads.fetch_add(1, Ordering::Relaxed);
                        if let Err(e) = open() {
                            let gone = Instant::now();
                            let at = swaps.load(Ordering::Acquire);
                            let names = opened.names().map(|names| names.join(" ")).unwrap_or_else(|e| e.to_string());
                            while open().is_err() && gone.elapsed() < Duration::from_secs(5) {
                                std::thread::yield_now();
                            }
                            longest.fetch_max(gone.elapsed().as_micros() as u64, Ordering::Relaxed);
                            note(format!("{:?} {:?}, back after {} swaps, folder held: {names}", e.raw_os_error(), e.kind(), swaps.load(Ordering::Acquire) - at));
                        }
                    }
                });
            }
            while Instant::now() < limit {
                let n = swaps.load(Ordering::Relaxed);
                let text: &[u8] = if n % 2 == 0 { b"2.0.0\r\n" } else { b"1.0.0\r\n" };
                let began = Instant::now();
                if let Err(e) = swap(&folder, text) {
                    note(format!("SWAP {:?} {e}", e.raw_os_error()));
                }
                slowest.fetch_max(began.elapsed().as_micros() as u64, Ordering::Relaxed);
                swaps.fetch_add(1, Ordering::Release);
            }
            going.store(false, Ordering::Release);
        });
        println!("RESULT {label}: swaps {} reads {} longest gap {} us, slowest swap {} us", swaps.load(Ordering::Relaxed), reads.load(Ordering::Relaxed), longest.load(Ordering::Relaxed), slowest.load(Ordering::Relaxed));
        for (what, n) in seen.lock().unwrap().iter().take(12) {
            println!("RESULT   {n} x {what}");
        }
    }

    #[test]
    fn ptr_probe() {
        run("staged rename (today)", 100, |folder, text| folder.replace("current", text));
        run("rewritten in place", 100, |folder, text| {
            let file = folder.entry("current", fs::FILE_GENERIC_WRITE, nt::FILE_OPEN, nt::FILE_NON_DIRECTORY_FILE)?;
            use std::os::windows::fs::FileExt;
            file.seek_write(text, 0)?;
            file.sync_all()
        });
    }
}
R
grep -n "pub fn names\|pub fn list\|pub fn entries" crates/ardia-fs/src/beneath_windows.rs
cargo test --locked -p ardia-fs --lib --no-run > /tmp/b.log 2>&1; echo "STEP build $?"; grep -aE -A9 "^error" /tmp/b.log | head -40
for n in 1 2 3; do cargo test --locked -p ardia-fs --lib ptr_probe -- --nocapture 2>&1 | grep -aE "^RESULT|test result|panicked" | sed "s/^RESULT/RESULT process $n/" & done; wait
exit 0
