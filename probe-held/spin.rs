
#[cfg(windows)]
#[allow(non_snake_case)]
fn cpu_ms() -> u64 {
    unsafe extern "system" {
        fn GetCurrentProcess() -> isize;
        fn GetProcessTimes(p: isize, a: *mut u64, b: *mut u64, k: *mut u64, u: *mut u64) -> i32;
    }
    let (mut a, mut b, mut k, mut u) = (0, 0, 0, 0);
    unsafe { GetProcessTimes(GetCurrentProcess(), &mut a, &mut b, &mut k, &mut u) };
    (k + u) / 10_000
}

#[cfg(windows)]
#[test]
fn probe_spin() {
    for case in ["left alone", "changed inside", "renamed only", "deleted", "swapped, parked kept", "swapped, parked deleted"] {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        mkdir(&at("live")); mkdir(&at("stage"));
        fs::write(at("live").join("a"), "1").unwrap(); fs::write(at("stage").join("a"), "2").unwrap();
        let (held, let_go) = mpsc::channel::<()>();
        let seen = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = Arc::clone(&seen);
        let mut watcher = notify::recommended_watcher(move |_: notify::Result<notify::Event>| { let _held = &held; count.fetch_add(1, Ordering::SeqCst); }).unwrap();
        watcher.watch(&at("live"), RecursiveMode::Recursive).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        match case {
            "changed inside" => fs::write(at("live").join("b"), "1").unwrap(),
            "renamed only" => fs::rename(at("live"), at("parked")).unwrap(),
            "deleted" => { let _ = fs::remove_dir_all(at("live")); }
            "swapped, parked kept" | "swapped, parked deleted" => {
                fs::rename(at("live"), at("parked")).unwrap(); fs::rename(at("stage"), at("live")).unwrap();
                if case.ends_with("deleted") { eprintln!("SPIN remove: {:?}", fs::remove_dir_all(at("parked"))); }
            }
            _ => {}
        }
        std::thread::sleep(Duration::from_millis(300));
        let before = cpu_ms(); std::thread::sleep(Duration::from_secs(1)); let used = cpu_ms() - before;
        let events = seen.load(Ordering::SeqCst);
        drop(watcher);
        let started = Instant::now();
        let ended = let_go.recv_timeout(Duration::from_secs(5)) == Err(mpsc::RecvTimeoutError::Disconnected);
        eprintln!("SPIN {case}: {used} ms of processor time in 1 s, {events} events, ends after a stop: {ended} ({} ms)", started.elapsed().as_millis());
        let gone = fs::remove_dir_all(at("live"));
        eprintln!("SPIN    after the folder is gone too ({gone:?}): ended {}", let_go.recv_timeout(Duration::from_secs(2)) == Err(mpsc::RecvTimeoutError::Disconnected));
    }
}

#[cfg(windows)]
#[test]
fn probe_spin_ours() {
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| dir.path().join(name);
    mkdir(&at("live")); fs::write(at("live").join("a"), "1").unwrap();
    let watcher = FolderWatcher::new(Box::new(|_| {}));
    watcher.watch(vec![to_s(&at("live"))]);
    std::thread::sleep(Duration::from_millis(200));
    for round in 0..60 {
        let (stage, parked) = (at(&format!("stage{round}")), at(&format!("parked{round}")));
        mkdir(&stage); fs::write(stage.join("a"), "2").unwrap();
        fs::rename(at("live"), &parked).unwrap(); fs::rename(&stage, at("live")).unwrap(); let _ = fs::remove_dir_all(&parked);
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(500));
    let before = cpu_ms(); std::thread::sleep(Duration::from_secs(1)); let used = cpu_ms() - before;
    let left = { let mut state = watcher.shared.state.lock(); state.letting_go.retain(|h| !h.ended()); state.letting_go.len() };
    let started = Instant::now(); watcher.stop();
    eprintln!("SPIN ours after 60 swaps: {used} ms of processor time in 1 s, {left} old watches never ended, stop took {} ms", started.elapsed().as_millis());
}
