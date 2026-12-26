set -uo pipefail
. scripts/lib/cargo-path.sh; ardia_cargo_on_path cargo
cat >> crates/ardia-fs/src/beneath_windows.rs <<'R'

#[cfg(test)]
mod ptr_probe {
    use super::*;
    use std::collections::BTreeMap;
    use std::os::windows::fs::FileExt;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::time::{Duration, Instant};

    const TEXTS: [&str; 2] = ["1.0.0", "10.20.30-beta.4"];

    fn run(label: &str, seconds: u64, swap: impl Fn(&Folder, &str) -> io::Result<()>) {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let folder = Folder::open(&root).unwrap();
        folder.replace("current", b"1.0.0\r\n").unwrap();
        std::fs::write(root.join("loop.cmd"), "@echo off\r\nsetlocal EnableDelayedExpansion\r\nset /a N=0\r\nset /a MISS=0\r\nset /a ODD=0\r\n:again\r\nset \"V=\"\r\nset /p V=<\"%~dp0current\"\r\nif not defined V set /a MISS+=1\r\nif defined V if not \"!V!\"==\"1.0.0\" if not \"!V!\"==\"10.20.30-beta.4\" set /a ODD+=1\r\nset /a N+=1\r\nif not exist \"%~dp0stop\" goto again\r\necho cmd reads !N! missing !MISS! odd !ODD!\r\n").unwrap();
        let shells: Vec<_> = (0..2).map(|_| {
            std::process::Command::new("cmd.exe").arg("/c").arg("loop.cmd").current_dir(dir.path())
                .stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().unwrap()
        }).collect();
        let seen: Mutex<BTreeMap<String, u64>> = Mutex::default();
        let slowest = AtomicU64::new(0);
        let (going, reads, swaps) = (AtomicBool::new(true), AtomicU64::new(0), AtomicU64::new(0));
        let note = |what: String| *seen.lock().unwrap().entry(what).or_default() += 1;
        let limit = Instant::now() + Duration::from_secs(seconds);
        std::thread::scope(|scope| {
            for kind in 0..6 {
                let (root, going, reads, note) = (&root, &going, &reads, &note);
                scope.spawn(move || {
                    let opened = Folder::open(root).unwrap();
                    while going.load(Ordering::Acquire) {
                        reads.fetch_add(1, Ordering::Relaxed);
                        let (who, got) = match kind {
                            0..=2 => ("ours", opened.read_bounded("current", 1024).and_then(|b| b.ok_or(io::ErrorKind::NotFound.into()))),
                            3 | 4 => ("std", std::fs::read(root.join("current"))),
                            _ => ("std", std::fs::read(root.join("current"))),
                        };
                        match got {
                            Ok(bytes) => {
                                let text = String::from_utf8_lossy(&bytes).into_owned();
                                if !TEXTS.contains(&text.trim()) { note(format!("{who}: odd text {text:?}")); }
                            }
                            Err(e) => note(format!("{who}: {:?} {:?}", e.raw_os_error(), e.kind())),
                        }
                    }
                });
            }
            while Instant::now() < limit {
                let n = swaps.load(Ordering::Relaxed);
                let began = Instant::now();
                if let Err(e) = swap(&folder, TEXTS[(n % 2) as usize]) {
                    note(format!("SWAP {:?} {e}", e.raw_os_error()));
                }
                slowest.fetch_max(began.elapsed().as_micros() as u64, Ordering::Relaxed);
                swaps.fetch_add(1, Ordering::Release);
            }
            going.store(false, Ordering::Release);
        });
        std::fs::write(root.join("stop"), "").unwrap();
        println!("RESULT {label}: swaps {} reads {} slowest swap {} us", swaps.load(Ordering::Relaxed), reads.load(Ordering::Relaxed), slowest.load(Ordering::Relaxed));
        for shell in shells {
            println!("RESULT   {}", String::from_utf8_lossy(&shell.wait_with_output().unwrap().stdout).trim());
        }
        for (what, n) in seen.lock().unwrap().iter().take(14) {
            println!("RESULT   {n} x {what}");
        }
    }

    #[link(name = "ktmw32")]
    unsafe extern "system" {
        fn CreateTransaction(a: *const std::ffi::c_void, b: *const std::ffi::c_void, c: u32, d: u32, e: u32, f: u32, g: *const u16) -> win::HANDLE;
        fn CommitTransaction(h: win::HANDLE) -> i32;
    }

    fn transacted(folder: &Folder, text: &str, share: u32) -> io::Result<()> {
        use std::os::windows::ffi::OsStrExt;
        use std::os::windows::io::OwnedHandle;
        let wide: Vec<u16> = folder.path()?.join("current").as_os_str().encode_wide().chain([0]).collect();
        let raw = unsafe { CreateTransaction(null(), null(), 0, 0, 0, 0, null()) };
        if raw == win::INVALID_HANDLE_VALUE { return Err(io::Error::last_os_error()); }
        let transaction = unsafe { OwnedHandle::from_raw_handle(raw) };
        let handle = unsafe { fs::CreateFileTransactedW(wide.as_ptr(), fs::FILE_GENERIC_READ | fs::FILE_GENERIC_WRITE, share, null(), fs::OPEN_EXISTING, fs::FILE_FLAG_OPEN_REPARSE_POINT, null_mut(), transaction.as_raw_handle(), null(), null()) };
        if handle == win::INVALID_HANDLE_VALUE { return Err(io::Error::last_os_error()); }
        let mut file = unsafe { File::from_raw_handle(handle) };
        let bytes = format!("{text}\r\n");
        file.write_all(bytes.as_bytes())?;
        file.set_len(bytes.len() as u64)?;
        drop(file);
        if unsafe { CommitTransaction(transaction.as_raw_handle()) } == 0 { return Err(io::Error::last_os_error()); }
        Ok(())
    }

    fn padded(file: &File, text: &str) -> io::Result<Vec<u8>> {
        let mut bytes = format!("{text}\r\n").into_bytes();
        let length = file.metadata()?.len() as usize;
        while bytes.len() < length { bytes.push(b'\n'); }
        Ok(bytes)
    }

    #[test]
    fn ptr_probe() {
        run("transaction that shares reads", 60, |folder, text| transacted(folder, text, fs::FILE_SHARE_READ));
        run("transaction that shares everything", 60, |folder, text| transacted(folder, text, SHARING));
        run("one write in place, then flushed", 60, |folder, text| {
            let file = folder.entry("current", fs::FILE_GENERIC_WRITE, nt::FILE_OPEN, nt::FILE_NON_DIRECTORY_FILE)?;
            let bytes = padded(&file, text)?;
            assert_eq!(file.seek_write(&bytes, 0)?, bytes.len());
            file.sync_all()
        });
    }
}
R
cargo test --locked -p ardia-fs --lib --no-run > /tmp/b.log 2>&1; echo "STEP build $?"; grep -aE -A9 "^error" /tmp/b.log | head -40
for n in 1 2 3; do cargo test --locked -p ardia-fs --lib ptr_probe -- --nocapture 2>&1 | grep -aE "^RESULT|test result|panicked" | sed "s/^RESULT/RESULT process $n/" & done; wait
exit 0
