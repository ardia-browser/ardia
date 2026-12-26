p='crates/ardia-app/src/folder_watch/backend.rs'; s=open(p).read()
a='    let _s = Slow("let_go", Instant::now());\n'; assert s.count(a)==1
s=s.replace(a,a+'''    let finished = Arc::new(std::sync::atomic::AtomicBool::new(false));
    struct Done(Arc<std::sync::atomic::AtomicBool>); impl Drop for Done { fn drop(&mut self) { self.0.store(true, std::sync::atomic::Ordering::SeqCst); } }
    let _done = Done(Arc::clone(&finished));
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(2));
        if finished.load(std::sync::atomic::Ordering::SeqCst) { return; }
        let id = std::process::id();
        for n in 0..2 {
            let out = std::process::Command::new(std::env::var("CDB").unwrap()).args(["-pv", "-p", &id.to_string(), "-c", "!runaway 7; ~*kc 40; q"]).output().unwrap();
            std::fs::write(format!("{}/stack-{id}-{n}.txt", std::env::var("STACKS").unwrap()), out.stdout).unwrap();
            if finished.load(std::sync::atomic::Ordering::SeqCst) { return; }
        }
    });
''')
open(p,'w').write(s)
