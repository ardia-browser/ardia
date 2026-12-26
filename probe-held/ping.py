p='crates/ardia-app/src/folder_watch/backend.rs'; s=open(p).read()
a='    let _s = Slow("let_go", Instant::now());\n'; assert s.count(a)==1
s=s.replace(a,a+'''    let finished = Arc::new(std::sync::atomic::AtomicBool::new(false));
    struct Done(Arc<std::sync::atomic::AtomicBool>); impl Drop for Done { fn drop(&mut self) { self.0.store(true, std::sync::atomic::Ordering::SeqCst); } }
    let _done = Done(Arc::clone(&finished));
    let empty = shared.state.lock().letting_go.is_empty();
    if !empty { std::thread::spawn(move || {
        let began = Instant::now(); let mut pings: Vec<u128> = Vec::new();
        while !finished.load(std::sync::atomic::Ordering::SeqCst) && pings.len() < 60 {
            let at = Instant::now(); let _ = std::thread::spawn(|| {}).join(); pings.push(at.elapsed().as_millis());
            std::thread::sleep(std::time::Duration::from_millis(150));
        }
        if began.elapsed().as_millis() > 700 { eprintln!("PING while waiting {} ms: a new thread took {:?} ms", began.elapsed().as_millis(), pings); }
    }); }
''')
open(p,'w').write(s)
