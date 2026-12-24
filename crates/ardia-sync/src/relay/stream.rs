use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use tungstenite::Message;
use tungstenite::client::IntoClientRequest;
use tungstenite::http::HeaderValue;
use url::Url;

use super::{HTTP, Relay, RelayError, StreamEvent, now_ms};

pub(super) fn spawn(
    relay: &Arc<Relay>,
    on_wake: Arc<dyn Fn() + Send + Sync>,
    stop: Arc<AtomicBool>,
    notify: Arc<tokio::sync::Notify>,
) -> StreamGuard {
    let Some((runtime, _)) = HTTP.as_ref() else {
        return StreamGuard { stop, notify };
    };
    let stop_bg = Arc::clone(&stop);
    let notify_bg = Arc::clone(&notify);
    let relay = Arc::clone(relay);
    runtime.spawn(async move {
        let mut backoff_ms = 500u64;
        while !stop_bg.load(Ordering::Acquire) {
            let relay_step = Arc::clone(&relay);
            let stop_step = Arc::clone(&stop_bg);
            let wake_step = Arc::clone(&on_wake);
            let session_step = uuid::Uuid::new_v4().to_string();
            let outcome = tokio::task::spawn_blocking(move || {
                run_ws_session(&relay_step, &stop_step, &wake_step, &session_step)
            })
            .await;
            match outcome {
                Ok(WsOutcome::Revoked) => return,
                Ok(WsOutcome::Goaway(jitter_ms)) => {
                    backoff_ms = 500;
                    wait_or_stop(
                        &notify_bg,
                        &stop_bg,
                        Duration::from_millis(jitter_ms.min(5_000)),
                    )
                    .await;
                }
                Ok(WsOutcome::ClosedAfterConnect) => {
                    backoff_ms = 500;
                    wait_or_stop(&notify_bg, &stop_bg, Duration::from_millis(250)).await;
                }
                Ok(WsOutcome::ConnectFailed) | Err(_) => {
                    wait_or_stop(&notify_bg, &stop_bg, Duration::from_millis(backoff_ms)).await;
                    backoff_ms = (backoff_ms * 2).min(15_000);
                }
            }
        }
    });
    StreamGuard { stop, notify }
}

pub struct StreamGuard {
    stop: Arc<AtomicBool>,
    notify: Arc<tokio::sync::Notify>,
}

impl Drop for StreamGuard {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.notify.notify_waiters();
    }
}

pub(super) enum WsOutcome {
    Revoked,
    Goaway(u64),
    ClosedAfterConnect,
    ConnectFailed,
}

pub(super) async fn wait_or_stop(
    notify: &tokio::sync::Notify,
    stop: &AtomicBool,
    duration: Duration,
) {
    let mut notified = std::pin::pin!(notify.notified());
    notified.as_mut().enable();
    if stop.load(Ordering::Acquire) {
        return;
    }
    let _ = tokio::time::timeout(duration, notified).await;
}

struct ConnectedGuard<'a>(&'a Relay);

impl Drop for ConnectedGuard<'_> {
    fn drop(&mut self) {
        self.0.ws_connected.store(false, Ordering::Release);
        self.0.mark_all_scopes_dirty();
    }
}

pub(super) fn run_ws_session(
    relay: &Relay,
    stop: &AtomicBool,
    on_wake: &Arc<dyn Fn() + Send + Sync>,
    session_id: &str,
) -> WsOutcome {
    let base = relay.base_url();
    let path = format!("/v1/chains/{}/stream", relay.chain_tag);
    let query = format!("session_id={session_id}&replace=true");
    let Ok(mut ws) = connect_ws(relay, &base, &path, &query) else {
        return WsOutcome::ConnectFailed;
    };
    relay.ws_connected.store(true, Ordering::Release);
    let _connected = ConnectedGuard(relay);
    let mut last_ping = Instant::now();
    while !stop.load(Ordering::Acquire) {
        match ws.read() {
            Ok(Message::Text(text)) => {
                if let Ok(event) = serde_json::from_str::<StreamEvent>(text.as_str()) {
                    match event {
                        StreamEvent::Op {
                            scope_tag,
                            server_seq,
                            file_id,
                            inline_b64,
                            ..
                        } => {
                            let decoded = inline_b64
                                .as_deref()
                                .and_then(|b64| STANDARD.decode(b64).ok());
                            {
                                let mut st = relay.state.lock();
                                match decoded {
                                    Some(bytes) => {
                                        if st.inline_cache.len() < 128 {
                                            st.inline_cache.insert(
                                                (scope_tag.clone(), file_id.clone()),
                                                bytes.clone(),
                                            );
                                        }
                                        if let Some(mirror) = st.scope_mirrors.get_mut(&scope_tag) {
                                            if mirror.ws_pending.len() < 64 {
                                                mirror
                                                    .ws_pending
                                                    .insert(server_seq, (file_id, bytes));
                                            } else {
                                                mirror.dirty = true;
                                            }
                                        }
                                    }
                                    None => {
                                        if let Some(mirror) = st.scope_mirrors.get_mut(&scope_tag) {
                                            mirror.dirty = true;
                                        }
                                    }
                                }
                            }
                            on_wake();
                        }
                        StreamEvent::Compacted { scope_tag, .. } => {
                            if let Some(mirror) =
                                relay.state.lock().scope_mirrors.get_mut(&scope_tag)
                            {
                                mirror.dirty = true;
                            }
                            on_wake();
                        }
                        StreamEvent::KeyRotated { .. } | StreamEvent::Hello { .. } => {
                            relay.mark_all_scopes_dirty();
                            on_wake();
                        }
                        StreamEvent::Revoked => {
                            relay.mark_all_scopes_dirty();
                            on_wake();
                            let _ = ws.close(None);
                            return WsOutcome::Revoked;
                        }
                        StreamEvent::Goaway { jitter_ms } => {
                            let _ = ws.close(None);
                            return WsOutcome::Goaway(jitter_ms);
                        }
                        StreamEvent::Pong { .. } => {}
                    }
                }
            }
            Ok(Message::Ping(p)) => {
                let _ = ws.send(Message::Pong(p));
            }
            Ok(Message::Close(_)) => break,
            Ok(_) => {}
            Err(tungstenite::Error::Io(ref err))
                if err.kind() == std::io::ErrorKind::WouldBlock
                    || err.kind() == std::io::ErrorKind::TimedOut =>
            {
                if last_ping.elapsed() >= Duration::from_secs(45) {
                    last_ping = Instant::now();
                    if ws
                        .send(Message::Text("{\"type\":\"ping\"}".into()))
                        .is_err()
                    {
                        break;
                    }
                }
            }
            Err(_) => break,
        }
    }
    let _ = ws.close(None);
    WsOutcome::ClosedAfterConnect
}

enum WsStream {
    Plain(TcpStream),
    Tls(Box<rustls::StreamOwned<rustls::ClientConnection, TcpStream>>),
}

impl Read for WsStream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            WsStream::Plain(s) => s.read(buf),
            WsStream::Tls(s) => s.read(buf),
        }
    }
}

impl Write for WsStream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            WsStream::Plain(s) => s.write(buf),
            WsStream::Tls(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            WsStream::Plain(s) => s.flush(),
            WsStream::Tls(s) => s.flush(),
        }
    }
}

fn connect_ws(
    relay: &Relay,
    base_url: &str,
    path: &str,
    query: &str,
) -> Result<tungstenite::WebSocket<WsStream>, RelayError> {
    let ws_base = if let Some(rest) = base_url.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = base_url.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        return Err(RelayError::Invalid);
    };
    let full = format!("{ws_base}{path}?{query}");
    let url = Url::parse(&full).map_err(|_| RelayError::Invalid)?;
    let host = url.host_str().ok_or(RelayError::Invalid)?.to_owned();
    let port = url.port_or_known_default().ok_or(RelayError::Invalid)?;
    let tcp = TcpStream::connect((host.as_str(), port)).map_err(|_| RelayError::Unavailable)?;
    let _ = tcp.set_nodelay(true);
    let _ = tcp.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = tcp.set_write_timeout(Some(Duration::from_secs(5)));

    let stream = if url.scheme() == "wss" {
        let mut root_store = rustls::RootCertStore::empty();
        for cert in rustls_native_certs::load_native_certs().certs {
            let _ = root_store.add(cert);
        }
        let cfg = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .map_err(|_| RelayError::Unavailable)?
        .with_root_certificates(root_store)
        .with_no_client_auth();
        let server_name =
            rustls::pki_types::ServerName::try_from(host).map_err(|_| RelayError::Invalid)?;
        let conn = rustls::ClientConnection::new(Arc::new(cfg), server_name)
            .map_err(|_| RelayError::Unavailable)?;
        WsStream::Tls(Box::new(rustls::StreamOwned::new(conn, tcp)))
    } else {
        WsStream::Plain(tcp)
    };

    let ts = now_ms();
    let sig = relay.sign("GET", path, ts, &[], None);
    let mut req = full
        .into_client_request()
        .map_err(|_| RelayError::Invalid)?;
    req.headers_mut().insert(
        "x-ardia-device",
        HeaderValue::from_str(&relay.device_id).map_err(|_| RelayError::Invalid)?,
    );
    req.headers_mut().insert(
        "x-ardia-timestamp",
        HeaderValue::from_str(&ts.to_string()).map_err(|_| RelayError::Invalid)?,
    );
    req.headers_mut().insert(
        "x-ardia-signature",
        HeaderValue::from_str(&sig).map_err(|_| RelayError::Invalid)?,
    );
    let (ws, _) = tungstenite::client(req, stream).map_err(|_| RelayError::Unavailable)?;
    Ok(ws)
}
