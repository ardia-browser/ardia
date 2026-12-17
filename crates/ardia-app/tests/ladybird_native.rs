#[cfg(target_os = "macos")]
fn main() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use ardia_app::ladybird::{LadybirdEvent, page, runtime, view};
    use ardia_state::TabId;
    use objc2::MainThreadMarker;
    use objc2_foundation::{NSDate, NSRunLoop};

    let _mtm = MainThreadMarker::new().expect("must run on macOS main thread");
    assert!(
        view::can_host_remote_layers(),
        "macOS CALayerHost must be available"
    );

    if !runtime::available() {
        eprintln!(
            "skipping live Ladybird native view test: {}",
            runtime::unavailable_reason()
        );
        return;
    }

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind test HTTP server");
    let port = listener.local_addr().unwrap().port();
    let server_stop = Arc::new(AtomicBool::new(false));
    let server_flag = Arc::clone(&server_stop);
    let server = std::thread::spawn(move || {
        let _ = listener.set_nonblocking(true);
        while !server_flag.load(Ordering::Acquire) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let mut buf = [0u8; 2048];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let body = if req.contains("GET /page2") {
                        "<!doctype html><html><head><title>Ladybird Native Page 2</title></head><body><h1>Page Two</h1></body></html>"
                    } else {
                        "<!doctype html><html><head><title>Ladybird Native Page 1</title></head><body><h1>Page One</h1><p>needle needle</p></body></html>"
                    };
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes());
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
    });

    let tab = TabId::new("ladybird-native-test-tab");
    let events: Arc<Mutex<Vec<LadybirdEvent>>> = Arc::new(Mutex::new(Vec::new()));
    let sink_events = Arc::clone(&events);
    let spec = page::PageSpec {
        tab: tab.clone(),
        profile: "test-profile".to_owned(),
        data_dir: None,
        private: true,
        url: format!("http://127.0.0.1:{port}/page1"),
        dark: false,
        muted: false,
        backdrop: Some(ardia_engine::Rgba {
            r: 0.14,
            g: 0.14,
            b: 0.14,
            a: 1.0,
        }),
        generation: page::next_generation(),
        sink: Arc::new(move |_tab, event| {
            sink_events.lock().unwrap().push(event);
        }),
    };

    let handle = page::open(spec).expect("open native ArdiaLadybirdView");
    assert!(!handle.as_ptr().is_null());
    assert!(page::has(&tab));
    assert_eq!(page::view(&tab), Some(handle));

    let pump_until = |timeout: Duration, mut pred: Box<dyn FnMut() -> bool>| -> bool {
        let deadline = Instant::now() + timeout;
        let run_loop = NSRunLoop::mainRunLoop();
        while Instant::now() < deadline {
            if pred() {
                return true;
            }
            let until = NSDate::dateWithTimeIntervalSinceNow(0.02);
            run_loop.runUntilDate(&until);
        }
        pred()
    };

    let loaded_first = pump_until(
        Duration::from_secs(15),
        Box::new({
            let events = Arc::clone(&events);
            let tab = tab.clone();
            move || {
                let has_ctx = page::remote_context_id(&tab).is_some();
                let log = events.lock().unwrap();
                let has_title = log.iter().any(|e| {
                    matches!(e, LadybirdEvent::Navigation(nav) if nav.title == "Ladybird Native Page 1")
                });
                let has_frame = log
                    .iter()
                    .any(|e| matches!(e, LadybirdEvent::FramePresented));
                has_ctx && has_title && has_frame
            }
        }),
    );
    assert!(
        loaded_first,
        "expected remote CALayerHost contextId, frame, and title; ctx={:?}, events={:?}",
        page::remote_context_id(&tab),
        *events.lock().unwrap()
    );

    page::find(&tab, "needle", true, true);
    let found_matches =
        pump_until(
            Duration::from_secs(5),
            Box::new({
                let events = Arc::clone(&events);
                move || {
                    events.lock().unwrap().iter().any(
                        |e| matches!(e, LadybirdEvent::FindMatches(Some(total), _) if *total >= 2),
                    )
                }
            }),
        );
    assert!(
        found_matches,
        "expected FindMatches(>=2) from Ladybird, events={:?}",
        *events.lock().unwrap()
    );
    page::stop_finding(&tab);

    page::load(&tab, &format!("http://127.0.0.1:{port}/page2"));
    let loaded_second = pump_until(
        Duration::from_secs(10),
        Box::new({
            let events = Arc::clone(&events);
            move || {
                events.lock().unwrap().iter().any(|e| {
                    matches!(e, LadybirdEvent::Navigation(nav) if nav.title == "Ladybird Native Page 2")
                })
            }
        }),
    );
    assert!(loaded_second, "expected navigation to Page 2");

    events.lock().unwrap().clear();
    page::go_back(&tab);
    let went_back = pump_until(
        Duration::from_secs(10),
        Box::new({
            let events = Arc::clone(&events);
            move || {
                events.lock().unwrap().iter().rev().take(15).any(
                    |e| matches!(e, LadybirdEvent::Navigation(nav) if nav.url.ends_with("/page1")),
                )
            }
        }),
    );
    assert!(went_back, "expected go_back to return to /page1");

    events.lock().unwrap().clear();
    page::go_forward(&tab);
    let observed = |matches: fn(&LadybirdEvent) -> bool| {
        let events = Arc::clone(&events);
        pump_until(
            Duration::from_secs(10),
            Box::new(move || events.lock().unwrap().iter().any(matches)),
        )
    };
    assert!(
        observed(
            |event| matches!(event, LadybirdEvent::Navigation(nav) if nav.url.ends_with("/page2") && !nav.loading && nav.title == "Ladybird Native Page 2")
        ),
        "forward navigation failed"
    );
    events.lock().unwrap().clear();
    page::zoom_step(&tab, 1);
    assert!(
        observed(|event| matches!(event, LadybirdEvent::Zoom(level) if *level > 1.0)),
        "zoom did not increase"
    );
    page::set_muted(&tab, true);
    page::recolor_backdrop(
        &tab,
        ardia_engine::Rgba {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 1.0,
        },
    );
    events.lock().unwrap().clear();
    page::reload(&tab, false);
    assert!(
        observed(|event| matches!(event, LadybirdEvent::Navigation(nav) if nav.loading)),
        "reload never started"
    );
    assert!(
        observed(
            |event| matches!(event, LadybirdEvent::Committed { url } if url.ends_with("/page2"))
        ),
        "reload never committed"
    );

    page::close(&tab);
    assert!(!page::has(&tab));
    assert!(page::view(&tab).is_none());

    page::shutdown_all();
    server_stop.store(true, Ordering::Release);
    let _ = server.join();
    println!("ladybird_native passed: CALayerHost + LibWeb + navigation + find + back + shutdown");
}

#[cfg(not(target_os = "macos"))]
fn main() {}
