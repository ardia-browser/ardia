#![cfg(target_os = "macos")]

use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::mach_ipc::{self, MachPort, MessageBuffer, ReceivePoll};
use super::protocol::{
    self, DecodedHubMessage, DecodedViewState, KeyEventPayload, MouseEventPayload,
    REMOTE_LAYER_KIND_CORE_ANIMATION_CONTEXT,
};
use super::runtime;

static NEXT_SERVER_SERIAL: AtomicU64 = AtomicU64::new(1);
static NEXT_INPUT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug)]
pub enum ViewNotification {
    RemoteLayer { context_id: u32 },
    PresentedFrame { width: i32, height: i32, dpr: f64 },
    State(DecodedViewState),
    Title(String),
    Url(String),
    Loading(bool),
    LoadStart,
    LoadFinish(String),
    NavigationCommit,
    Find { current: u64, total: Option<u64> },
    OpenUrl { url: String, background: bool },
    Close,
    Crashed,
    Snapshot { request_id: u64, has_bitmap: bool },
}

pub type ViewListener = Arc<dyn Fn(ViewNotification) + Send + Sync>;

struct PendingSync {
    init_done: bool,
    created_view: Option<(u64, DecodedViewState)>,
    closed: bool,
}

struct HubProcess(Child);

impl Drop for HubProcess {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub struct HubSession {
    send_port: Mutex<MachPort>,
    child: Mutex<Option<HubProcess>>,
    listeners: Arc<Mutex<HashMap<u64, ViewListener>>>,
    sync_state: Arc<(Mutex<PendingSync>, Condvar)>,
    stop: Arc<AtomicBool>,
    reader: Mutex<Option<JoinHandle<()>>>,
}

impl HubSession {
    pub fn spawn(profile_dir: Option<PathBuf>, private: bool, dark: bool) -> io::Result<Arc<Self>> {
        let hub_bin = runtime::hub_path().ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotFound, runtime::unavailable_reason())
        })?;

        let bootstrap_recv = MachPort::allocate_receive_right()?;
        bootstrap_recv.raise_queue_limit();
        let pid = std::process::id();
        let serial = NEXT_SERVER_SERIAL.fetch_add(1, Ordering::Relaxed);
        let service_name = format!("org.ardia.LadybirdUI.{pid}.{serial}");
        mach_ipc::register_bootstrap_service(&bootstrap_recv, &service_name)?;

        let ui_recv = MachPort::allocate_receive_right()?;
        ui_recv.raise_queue_limit();
        let ui_send_for_hub = ui_recv.make_send_right()?;
        let _ = ui_recv.request_no_senders_notification();

        let hub_recv = MachPort::allocate_receive_right()?;
        hub_recv.raise_queue_limit();
        let hub_send_for_ui = hub_recv.make_send_right()?;

        let mut command = Command::new(&hub_bin);
        if private || profile_dir.is_none() {
            command.arg("--temporary-profile");
        } else if let Some(dir) = profile_dir {
            std::fs::create_dir_all(&dir)?;
            command.arg(format!("--profile-path={}", dir.display()));
        }
        command
            .arg(format!(
                "--ui-info={}",
                protocol::encode_default_ui_info_hex(dark)
            ))
            .arg(format!("--ui-pid={pid}"))
            .arg(format!("--ui-mach-server={service_name}"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        let mut child = HubProcess(command.spawn()?);
        let child_pid = child.0.id() as i32;

        let deadline = Instant::now() + Duration::from_secs(10);
        let mut bootstrapped = false;
        while Instant::now() < deadline {
            if let Ok(Some(status)) = child.0.try_wait() {
                return Err(io::Error::other(format!(
                    "ladybird-hub exited before Mach bootstrap ({status})"
                )));
            }
            if let Some(req) = mach_ipc::receive_bootstrap_request(&bootstrap_recv, 200)?
                && req.pid == child_pid
                && let Some(reply_port) = req.reply_port
            {
                mach_ipc::send_transport_ports_to_child(reply_port, hub_recv, ui_send_for_hub)?;
                bootstrapped = true;
                break;
            }
        }
        drop(bootstrap_recv);
        if !bootstrapped {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "timed out waiting for ladybird-hub Mach bootstrap",
            ));
        }

        let listeners: Arc<Mutex<HashMap<u64, ViewListener>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let sync_state = Arc::new((
            Mutex::new(PendingSync {
                init_done: false,
                created_view: None,
                closed: false,
            }),
            Condvar::new(),
        ));
        let stop = Arc::new(AtomicBool::new(false));

        let reader_listeners = Arc::clone(&listeners);
        let reader_sync = Arc::clone(&sync_state);
        let reader_stop = Arc::clone(&stop);
        let carried = crate::counted::carried();
        let reader = std::thread::Builder::new()
            .name(format!("ladybird-hub-ipc-{serial}"))
            .spawn(move || {
                let _counting = carried.enter();
                reader_loop(ui_recv, reader_listeners, reader_sync, reader_stop)
            })?;

        let session = Arc::new(Self {
            send_port: Mutex::new(hub_send_for_ui),
            child: Mutex::new(Some(child)),
            listeners,
            sync_state,
            stop,
            reader: Mutex::new(Some(reader)),
        });

        session.send(&protocol::encode_initialize())?;
        session.wait_initialized(Duration::from_secs(10))?;
        session.send(&protocol::encode_ui_did_start())?;
        Ok(session)
    }

    fn send(&self, payload: &[u8]) -> io::Result<()> {
        let port = self.send_port.lock().unwrap_or_else(|e| e.into_inner());
        mach_ipc::send_data_message(&port, payload)
    }

    fn wait_initialized(&self, timeout: Duration) -> io::Result<()> {
        let (lock, cv) = &*self.sync_state;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let deadline = Instant::now() + timeout;
        while !guard.init_done && !guard.closed {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "timed out waiting for ladybird-hub initialize()",
                ));
            }
            let (next, _) = cv
                .wait_timeout(guard, remaining)
                .unwrap_or_else(|e| e.into_inner());
            guard = next;
        }
        if guard.init_done {
            Ok(())
        } else {
            Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "ladybird-hub disconnected during initialize()",
            ))
        }
    }

    pub fn create_view(
        &self,
        private: bool,
        dpr: f64,
        prefer_dark: bool,
        listener: ViewListener,
    ) -> io::Result<(u64, DecodedViewState)> {
        {
            let (lock, _) = &*self.sync_state;
            let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            guard.created_view = None;
        }
        self.send(&protocol::encode_create_view(private, dpr, prefer_dark))?;
        let (lock, cv) = &*self.sync_state;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let deadline = Instant::now() + Duration::from_secs(10);
        while guard.created_view.is_none() && !guard.closed {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "timed out waiting for ladybird-hub create_view()",
                ));
            }
            let (next, _) = cv
                .wait_timeout(guard, remaining)
                .unwrap_or_else(|e| e.into_inner());
            guard = next;
        }
        let Some((view_id, state)) = guard.created_view.take() else {
            return Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "ladybird-hub disconnected during create_view()",
            ));
        };
        drop(guard);
        self.listeners
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(view_id, listener);
        Ok((view_id, state))
    }

    pub fn destroy_view(&self, view_id: u64) {
        self.listeners
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&view_id);
        let _ = self.send(&protocol::encode_destroy_view(view_id));
    }

    pub fn set_hosts_remote_layer(&self, view_id: u64, hosts: bool) {
        let _ = self.send(&protocol::encode_view_set_hosts_remote_layer(
            view_id, hosts,
        ));
    }

    pub fn set_wants_frame_notifications(&self, view_id: u64, wants: bool) {
        let _ = self.send(&protocol::encode_view_set_wants_frame_notifications(
            view_id, wants,
        ));
    }

    pub fn set_viewport(&self, view_id: u64, width: i32, height: i32, dpr: f64) {
        let _ = self.send(&protocol::encode_view_set_viewport(
            view_id, width, height, dpr,
        ));
    }

    pub fn set_visibility(&self, view_id: u64, visible: bool) {
        let _ = self.send(&protocol::encode_view_set_visibility(view_id, visible));
    }

    pub fn set_focus(&self, view_id: u64, focused: bool) {
        let _ = self.send(&protocol::encode_view_set_focus(view_id, focused));
    }

    pub fn set_dark_canvas(&self, view_id: u64, dark: bool) {
        let _ = self.send(&protocol::encode_view_set_dark_canvas(view_id, dark));
    }

    pub fn load(&self, view_id: u64, url: &str) {
        let _ = self.send(&protocol::encode_view_load(view_id, url));
    }

    pub fn load_html(&self, view_id: u64, html: &str) {
        let _ = self.send(&protocol::encode_view_load_html(view_id, html));
    }

    pub fn reload(&self, view_id: u64, bypass_cache: bool) {
        let _ = self.send(&protocol::encode_view_reload(view_id, bypass_cache));
    }

    pub fn stop_loading(&self, view_id: u64) {
        let _ = self.send(&protocol::encode_view_stop_loading(view_id));
    }

    pub fn traverse_history(&self, view_id: u64, delta: i32) {
        let _ = self.send(&protocol::encode_view_traverse_history_by_delta(
            view_id, delta,
        ));
    }

    pub fn zoom_step(&self, view_id: u64, direction: i32) {
        let _ = self.send(&protocol::encode_view_zoom_step(view_id, direction));
    }

    pub fn toggle_mute(&self, view_id: u64) {
        let _ = self.send(&protocol::encode_view_toggle_mute(view_id));
    }

    pub fn find(&self, view_id: u64, query: &str) {
        let _ = self.send(&protocol::encode_view_find_in_page(view_id, query));
    }

    pub fn find_next(&self, view_id: u64, forward: bool) {
        let _ = self.send(&protocol::encode_view_find_next(view_id, forward));
    }

    pub fn find_end(&self, view_id: u64) {
        let _ = self.send(&protocol::encode_view_find_end(view_id));
    }

    pub fn take_frame_snapshot(&self, view_id: u64, request_id: u64) {
        let _ = self.send(&protocol::encode_view_take_frame_snapshot(
            view_id, request_id,
        ));
    }

    pub fn send_mouse_event(&self, view_id: u64, event: MouseEventPayload) {
        let id = NEXT_INPUT_ID.fetch_add(1, Ordering::Relaxed);
        let _ = self.send(&protocol::encode_view_mouse_event(view_id, id, event));
    }

    pub fn send_key_event(&self, view_id: u64, event: KeyEventPayload) {
        let id = NEXT_INPUT_ID.fetch_add(1, Ordering::Relaxed);
        let _ = self.send(&protocol::encode_view_key_event(view_id, id, event));
    }

    pub fn send_pinch_event(
        &self,
        view_id: u64,
        x: i32,
        y: i32,
        modifiers: u32,
        scale_delta: f64,
        continues: bool,
    ) {
        let id = NEXT_INPUT_ID.fetch_add(1, Ordering::Relaxed);
        let _ = self.send(&protocol::encode_view_pinch_event(
            view_id,
            x,
            y,
            modifiers,
            scale_delta,
            continues,
            id,
        ));
    }

    pub fn is_alive(&self) -> bool {
        let (lock, _) = &*self.sync_state;
        !lock.lock().unwrap_or_else(|e| e.into_inner()).closed
    }

    pub fn shutdown(&self) {
        self.stop.store(true, Ordering::Release);
        drop(self.child.lock().unwrap_or_else(|e| e.into_inner()).take());
        if let Some(handle) = self.reader.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = handle.join();
        }
    }
}

impl Drop for HubSession {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn dispatch_listener(
    listeners: &Arc<Mutex<HashMap<u64, ViewListener>>>,
    view_id: u64,
    note: ViewNotification,
) {
    let listener = listeners
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&view_id)
        .cloned();
    if let Some(listener) = listener {
        listener(note);
    }
}

fn reader_loop(
    receive_port: MachPort,
    listeners: Arc<Mutex<HashMap<u64, ViewListener>>>,
    sync_state: Arc<(Mutex<PendingSync>, Condvar)>,
    stop: Arc<AtomicBool>,
) {
    let mut buffer = MessageBuffer::new(65536);
    while !stop.load(Ordering::Acquire) {
        match mach_ipc::receive_data_message(&mut buffer, &receive_port, 100) {
            Ok(ReceivePoll::TimedOut) => continue,
            Ok(ReceivePoll::PeerClosed) | Err(_) => break,
            Ok(ReceivePoll::Message(msg)) => {
                let Some(decoded) = protocol::decode_hub_message(&msg.payload) else {
                    continue;
                };
                match decoded {
                    DecodedHubMessage::InitializeResponse => {
                        let (lock, cv) = &*sync_state;
                        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                        guard.init_done = true;
                        cv.notify_all();
                    }
                    DecodedHubMessage::CreateViewResponse { view_id, state } => {
                        let (lock, cv) = &*sync_state;
                        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                        guard.created_view = Some((view_id, state));
                        cv.notify_all();
                    }
                    DecodedHubMessage::ViewSetRemoteLayer {
                        view_id,
                        kind,
                        context_id,
                    } => {
                        if kind == REMOTE_LAYER_KIND_CORE_ANIMATION_CONTEXT && context_id != 0 {
                            dispatch_listener(
                                &listeners,
                                view_id,
                                ViewNotification::RemoteLayer {
                                    context_id: context_id as u32,
                                },
                            );
                        }
                    }
                    DecodedHubMessage::ViewDidPresentFrameInRemoteLayer {
                        view_id,
                        width,
                        height,
                        dpr,
                    } => {
                        dispatch_listener(
                            &listeners,
                            view_id,
                            ViewNotification::PresentedFrame { width, height, dpr },
                        );
                    }
                    DecodedHubMessage::ViewDidTakeFrameSnapshot {
                        view_id,
                        request_id,
                        has_bitmap,
                    } => {
                        dispatch_listener(
                            &listeners,
                            view_id,
                            ViewNotification::Snapshot {
                                request_id,
                                has_bitmap,
                            },
                        );
                    }
                    DecodedHubMessage::ViewStateChanged { view_id, state } => {
                        dispatch_listener(&listeners, view_id, ViewNotification::State(state));
                    }
                    DecodedHubMessage::ViewTitleChange { view_id, title } => {
                        dispatch_listener(&listeners, view_id, ViewNotification::Title(title));
                    }
                    DecodedHubMessage::ViewUrlChange { view_id, url } => {
                        dispatch_listener(&listeners, view_id, ViewNotification::Url(url));
                    }
                    DecodedHubMessage::ViewLoadingStateChange { view_id, loading } => {
                        dispatch_listener(&listeners, view_id, ViewNotification::Loading(loading));
                    }
                    DecodedHubMessage::ViewLoadStart { view_id }
                    | DecodedHubMessage::ViewNavigationLoadStart { view_id, .. } => {
                        dispatch_listener(&listeners, view_id, ViewNotification::LoadStart);
                    }
                    DecodedHubMessage::ViewLoadFinish { view_id, url }
                    | DecodedHubMessage::ViewNavigationLoadFinish { view_id, url } => {
                        dispatch_listener(&listeners, view_id, ViewNotification::LoadFinish(url));
                    }
                    DecodedHubMessage::ViewTopLevelNavigationCommit { view_id } => {
                        dispatch_listener(&listeners, view_id, ViewNotification::NavigationCommit);
                    }
                    DecodedHubMessage::ViewClose { view_id } => {
                        dispatch_listener(&listeners, view_id, ViewNotification::Close);
                    }
                    DecodedHubMessage::ViewFindInPage {
                        view_id,
                        current_match_index,
                        total_match_count,
                    } => {
                        dispatch_listener(
                            &listeners,
                            view_id,
                            ViewNotification::Find {
                                current: current_match_index,
                                total: total_match_count,
                            },
                        );
                    }
                    DecodedHubMessage::ViewWebContentCrashed { view_id } => {
                        dispatch_listener(&listeners, view_id, ViewNotification::Crashed);
                    }
                    DecodedHubMessage::AppOpenUrlInNewTab {
                        url,
                        activate,
                        source_view_id,
                    } => {
                        if let Some(view_id) = source_view_id {
                            dispatch_listener(
                                &listeners,
                                view_id,
                                ViewNotification::OpenUrl {
                                    url,
                                    background: !activate,
                                },
                            );
                        }
                    }
                    DecodedHubMessage::Ignored { .. } => {}
                }
            }
        }
    }
    let (lock, cv) = &*sync_state;
    let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
    guard.closed = true;
    cv.notify_all();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn live_ladybird_hub_loads_page_and_provides_remote_layer() {
        if !runtime::available() {
            return;
        }
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind test server");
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
                        let body = if req.contains("GET /second") {
                            "<!doctype html><html><head><title>Ardia Ladybird Second</title></head><body style='background:#112233;color:#fff'><h1>Second Page</h1></body></html>"
                        } else {
                            "<!doctype html><html><head><title>Ardia Ladybird First</title></head><body style='background:#224466;color:#fff'><input style='position:fixed;inset:0;width:200px;height:60px' oninput='document.title=this.value'><h1>Hello LibWeb</h1><p>findme match</p></body></html>"
                        };
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = stream.write_all(resp.as_bytes());
                    }
                    Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });

        let hub = HubSession::spawn(None, true, false).expect("spawn ladybird-hub");
        let events: Arc<Mutex<Vec<ViewNotification>>> = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&events);
        let (view_id, _initial) = hub
            .create_view(
                true,
                2.0,
                false,
                Arc::new(move |note| {
                    seen.lock().unwrap().push(note);
                }),
            )
            .expect("create Ladybird view");
        assert!(view_id > 0);

        hub.set_hosts_remote_layer(view_id, true);
        hub.set_wants_frame_notifications(view_id, true);
        hub.set_visibility(view_id, true);
        hub.set_viewport(view_id, 1280, 800, 2.0);
        let first_url = format!("http://127.0.0.1:{port}/first");
        hub.load(view_id, &first_url);

        let deadline = Instant::now() + Duration::from_secs(15);
        let mut got_title = false;
        let mut got_remote_layer = 0u32;
        let mut got_frame = false;
        while Instant::now() < deadline {
            {
                let log = events.lock().unwrap();
                for note in log.iter() {
                    match note {
                        ViewNotification::Title(t) if t == "Ardia Ladybird First" => {
                            got_title = true;
                        }
                        ViewNotification::State(s) if s.title == "Ardia Ladybird First" => {
                            got_title = true;
                        }
                        ViewNotification::RemoteLayer { context_id } if *context_id != 0 => {
                            got_remote_layer = *context_id;
                        }
                        ViewNotification::PresentedFrame { width, height, .. }
                            if *width > 0 && *height > 0 =>
                        {
                            got_frame = true;
                        }
                        _ => {}
                    }
                }
            }
            if got_title && got_remote_layer != 0 && got_frame {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }

        assert!(
            got_title,
            "expected LibWeb title 'Ardia Ladybird First', events={:?}",
            *events.lock().unwrap()
        );
        assert_ne!(
            got_remote_layer, 0,
            "expected CoreAnimation CALayerHost contextId"
        );
        assert!(
            got_frame,
            "expected Ladybird compositor to present a frame in remote layer"
        );

        hub.set_focus(view_id, true);
        for kind in [0, 1] {
            hub.send_mouse_event(
                view_id,
                MouseEventPayload {
                    kind,
                    x: 80,
                    y: 40,
                    screen_x: 80,
                    screen_y: 40,
                    button: 1,
                    buttons: u8::from(kind == 0),
                    modifiers: 0,
                    wheel_delta_x: 0.0,
                    wheel_delta_y: 0.0,
                    wheel_tick_120ths_x: 0.0,
                    wheel_tick_120ths_y: 0.0,
                    wheel_precision: 0,
                    scroll_phase: 0,
                    click_count: 1,
                },
            );
        }
        for kind in [0, 1] {
            hub.send_key_event(
                view_id,
                KeyEventPayload {
                    kind,
                    key: b'A',
                    modifiers: 0,
                    code_point: u32::from(b'a'),
                    repeat: false,
                    should_insert_text: kind == 0,
                },
            );
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        while !events.lock().unwrap().iter().any(|event| {
            matches!(event, ViewNotification::Title(t) if t == "a")
                || matches!(event, ViewNotification::State(s) if s.title == "a")
        }) {
            assert!(
                Instant::now() < deadline,
                "expected click and keyboard input in LibWeb"
            );
            std::thread::park_timeout(Duration::from_millis(20));
        }

        let second_url = format!("http://127.0.0.1:{port}/second");
        hub.load(view_id, &second_url);
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut got_second = false;
        while Instant::now() < deadline {
            if events.lock().unwrap().iter().any(|n| {
                matches!(n, ViewNotification::Title(t) if t == "Ardia Ladybird Second")
                    || matches!(n, ViewNotification::State(s) if s.title == "Ardia Ladybird Second")
            }) {
                got_second = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(got_second, "expected navigation to second page");

        events.lock().unwrap().clear();
        hub.traverse_history(view_id, -1);
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut went_back = false;
        while Instant::now() < deadline {
            if events.lock().unwrap().iter().rev().take(20).any(|n| {
                matches!(n, ViewNotification::Url(u) if u.ends_with("/first"))
                    || matches!(n, ViewNotification::State(s) if s.url.ends_with("/first"))
            }) {
                went_back = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(went_back, "expected back navigation to /first");

        hub.destroy_view(view_id);
        hub.shutdown();
        server_stop.store(true, Ordering::Release);
        let _ = server.join();
    }
}
