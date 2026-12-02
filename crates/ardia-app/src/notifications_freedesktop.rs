use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use futures_lite::StreamExt;
use oo7::zbus;
use oo7::zbus::zvariant::{Structure, Value};
use parking_lot::{Condvar, Mutex};

use super::{
    IconPosted, NotificationResponse, Notifier, PostDone, PostReport, Responder, RichNotification,
};

pub const DESTINATION: &str = "org.freedesktop.Notifications";
pub const PATH: &str = "/org/freedesktop/Notifications";
pub const INTERFACE: &str = "org.freedesktop.Notifications";
pub const MAX_TRACKED: usize = 64;
pub const MAX_EARLY: usize = 16;
pub const MAX_TITLE_BYTES: usize = 1024;
pub const MAX_BODY_BYTES: usize = 4096;
const MAX_PENDING: usize = 16;
const CLOSED_BY_USER: u32 = 2;
const CALL_WAIT: Duration = Duration::from_secs(5);
const PORTAL_DESTINATION: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const PORTAL_INTERFACE: &str = "org.freedesktop.portal.Notification";
const ACTIVATION_WAIT: Duration = Duration::from_secs(5);
const MAX_ICON_BYTES: u64 = 1024 * 1024;
static NEXT_PORTAL_ID: AtomicU32 = AtomicU32::new(1);

fn dbus_text(text: &str, max: usize) -> String {
    cut(&text.replace('\0', ""), max)
}

fn desktop_entry() -> String {
    let id = crate::system_setup::desktop_id(std::env::var("FLATPAK_ID").ok().as_deref());
    id.strip_suffix(".desktop").unwrap_or(&id).to_owned()
}

pub fn cut(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_owned();
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

pub fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

pub fn shown_body(note: &RichNotification) -> String {
    let body = match note.subtitle.as_deref().filter(|s| !s.is_empty()) {
        Some(subtitle) if note.body.is_empty() => subtitle.to_owned(),
        Some(subtitle) => format!("{subtitle}\n{}", note.body),
        None => note.body.clone(),
    };
    cut(&body, MAX_BODY_BYTES)
}

#[derive(Clone, Debug, PartialEq)]
struct Shown {
    id: String,
    server: u32,
    dismissible: bool,
    info: Vec<(String, String)>,
    eligible: bool,
    activation: Option<(Instant, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Signal {
    Activation(String),
    Invoked,
    Closed(u32),
}

#[derive(Default)]
pub struct Tracked {
    shown: VecDeque<Shown>,
    early: VecDeque<(u32, Signal)>,
    posting: bool,
}

pub struct Added {
    pub evicted: Vec<u32>,
    pub answered: Option<NotificationResponse>,
}

impl Tracked {
    pub fn forget_all(&mut self) {
        self.shown.clear();
        self.finish_post();
    }

    fn begin_post(&mut self) {
        self.posting = true;
    }

    fn finish_post(&mut self) {
        self.posting = false;
        self.early.clear();
    }

    pub fn server_of(&self, id: &str) -> Option<u32> {
        self.shown.iter().find(|s| s.id == id).map(|s| s.server)
    }

    pub fn add(
        &mut self,
        id: &str,
        server: u32,
        dismissible: bool,
        info: Vec<(String, String)>,
        eligible: bool,
    ) -> Added {
        self.shown.retain(|s| s.id != id && s.server != server);
        self.shown.push_back(Shown {
            id: id.to_owned(),
            server,
            dismissible,
            info,
            eligible,
            activation: None,
        });
        let mut evicted = Vec::new();
        while self.shown.len() > MAX_TRACKED {
            if let Some(oldest) = self.shown.pop_front() {
                evicted.push(oldest.server);
            }
        }
        let mut answered = None;
        while let Some(at) = self.early.iter().position(|(early, _)| *early == server) {
            let (_, signal) = self.early.remove(at).unwrap();
            if let Some(response) = self.response(server, signal) {
                answered = Some(response);
                break;
            }
        }
        Added { evicted, answered }
    }

    fn suppress(&mut self, ids: &[String]) {
        for shown in &mut self.shown {
            if ids.contains(&shown.id) {
                shown.eligible = false;
            }
        }
    }

    fn servers_for(&self, ids: &HashSet<String>) -> Vec<u32> {
        self.shown
            .iter()
            .filter(|shown| ids.contains(&shown.id))
            .map(|shown| shown.server)
            .collect()
    }

    fn forget_server(&mut self, server: u32) {
        self.shown.retain(|shown| shown.server != server);
    }

    pub fn response(&mut self, server: u32, signal: Signal) -> Option<NotificationResponse> {
        let Some(at) = self.shown.iter().position(|s| s.server == server) else {
            if !self.posting {
                return None;
            }
            self.early.push_back((server, signal));
            while self.early.len() > MAX_EARLY {
                self.early.pop_front();
            }
            return None;
        };
        let shown = &mut self.shown[at];
        if !shown.eligible {
            return None;
        }
        if let Signal::Activation(token) = signal {
            if !token.is_empty() && token.len() <= 4096 {
                shown.activation = Some((Instant::now(), token));
            }
            return None;
        }
        let shown = self.shown.remove(at)?;
        let action = match signal {
            Signal::Invoked => "click",
            Signal::Closed(CLOSED_BY_USER) if shown.dismissible => "close",
            _ => return None,
        };
        Some(NotificationResponse {
            id: shown.id,
            action: action.to_owned(),
            activation_token: shown
                .activation
                .filter(|(at, _)| at.elapsed() < ACTIVATION_WAIT)
                .map(|(_, token)| token),
            info: shown.info,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Backend {
    #[default]
    Desktop,
    Portal,
}

impl Backend {
    fn endpoint(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Desktop => (DESTINATION, PATH, INTERFACE),
            Self::Portal => (PORTAL_DESTINATION, PORTAL_PATH, PORTAL_INTERFACE),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Service {
    backend: Backend,
    owner: Option<String>,
    markup: Option<bool>,
}

fn portal_id(id: u32) -> String {
    format!("ardia-{}-{id}", std::process::id())
}

struct Shared {
    tracked: Mutex<Tracked>,
    responder: Option<Responder>,
    service: Mutex<Service>,
    bus: Option<String>,
}

async fn bus_of(address: Option<&str>) -> zbus::Result<zbus::Connection> {
    match address {
        Some(address) => zbus::connection::Builder::address(address)?.build().await,
        None => zbus::Connection::session().await,
    }
}

impl Shared {
    fn adopt(&self, backend: Backend, owner: Option<String>) {
        let mut known = self.service.lock();
        if known.backend != backend || known.owner != owner {
            self.tracked.lock().forget_all();
            *known = Service {
                backend,
                owner,
                markup: None,
            };
        }
    }

    fn answer(&self, response: NotificationResponse) {
        if let Some(responder) = &self.responder {
            responder(response);
        }
    }
}

enum Job {
    Show(RichNotification, Option<PostDone>, Arc<AtomicBool>),
    Remove(HashSet<String>),
}

impl Job {
    fn rejected(self) {
        if let Self::Show(_, Some(done), _) = self {
            done(PostReport {
                failed: true,
                ..PostReport::default()
            });
        }
    }
}

#[derive(Default)]
struct Pending {
    posts: VecDeque<crate::counted::Counted<Job>>,
    removals: Option<crate::counted::Counted<Job>>,
    posting: Option<(String, Arc<AtomicBool>)>,
    closed: bool,
}

#[derive(Default)]
struct JobQueue {
    pending: Mutex<Pending>,
    ready: Condvar,
}

impl JobQueue {
    fn push(&self, post: Job) {
        let mut pending = self.pending.lock();
        if pending.posts.len() == MAX_PENDING {
            drop(pending);
            post.rejected();
        } else {
            pending.posts.push_back(crate::counted::Counted::new(post));
            self.ready.notify_one();
        }
    }

    fn remove(&self, tracked: &Mutex<Tracked>, ids: &[String]) {
        let mut pending = self.pending.lock();
        let (cancelled, remaining): (VecDeque<_>, VecDeque<_>) = pending
            .posts
            .drain(..)
            .partition(|job| matches!(job.get(), Job::Show(note, _, _) if ids.contains(&note.id)));
        pending.posts = remaining;
        let posting = pending.posting.as_ref();
        let mut tracked = tracked.lock();
        if let Some((id, cancelled)) = posting
            && ids.contains(id)
        {
            cancelled.store(true, Ordering::Relaxed);
        }
        tracked.suppress(ids);
        let relevant: HashSet<_> = ids
            .iter()
            .filter(|id| {
                posting.is_some_and(|(posting, _)| posting == *id)
                    || tracked.server_of(id).is_some()
            })
            .cloned()
            .collect();
        drop(tracked);
        if !relevant.is_empty() {
            if let Some(removals) = pending.removals.as_mut()
                && let Job::Remove(ids) = removals.get_mut()
            {
                ids.extend(relevant);
            } else {
                pending.removals = Some(crate::counted::Counted::new(Job::Remove(relevant)));
            }
            self.ready.notify_one();
        }
        drop(pending);
        for job in cancelled {
            job.run(|job| {
                if let Job::Show(_, Some(done), _) = job {
                    done(PostReport::default());
                }
            });
        }
    }

    fn next(&self) -> Option<crate::counted::Counted<Job>> {
        let mut pending = self.pending.lock();
        pending.posting = None;
        loop {
            if let Some(removals) = pending.removals.take() {
                return Some(removals);
            }
            if let Some(post) = pending.posts.pop_front() {
                if let Job::Show(note, _, cancelled) = post.get() {
                    pending.posting = Some((note.id.clone(), cancelled.clone()));
                }
                return Some(post);
            }
            if pending.closed {
                return None;
            }
            self.ready.wait(&mut pending);
        }
    }

    fn close(&self) {
        self.pending.lock().closed = true;
        self.ready.notify_one();
    }
}

pub struct DesktopNotifications {
    shared: Arc<Shared>,
    jobs: Mutex<Option<Arc<JobQueue>>>,
}

impl Drop for DesktopNotifications {
    fn drop(&mut self) {
        if let Some(jobs) = self.jobs.get_mut() {
            jobs.close();
        }
    }
}

impl Default for DesktopNotifications {
    fn default() -> Self {
        DesktopNotifications::answering(None, None)
    }
}

fn run<T>(work: impl std::future::Future<Output = zbus::Result<T>>) -> zbus::Result<T> {
    async_io::block_on(futures_lite::future::or(work, async {
        async_io::Timer::after(CALL_WAIT).await;
        Err(zbus::Error::Failure(
            "the notification service didn't answer".into(),
        ))
    }))
}

async fn close(
    connection: &zbus::Connection,
    backend: Backend,
    owner: &str,
    server: u32,
) -> zbus::Result<()> {
    let (_, path, iface) = backend.endpoint();
    match backend {
        Backend::Desktop => {
            connection
                .call_method(
                    Some(owner),
                    path,
                    Some(iface),
                    "CloseNotification",
                    &(server,),
                )
                .await?
        }
        Backend::Portal => {
            connection
                .call_method(
                    Some(owner),
                    path,
                    Some(iface),
                    "RemoveNotification",
                    &(portal_id(server),),
                )
                .await?
        }
    };
    Ok(())
}

async fn service_owner(connection: &zbus::Connection, name: &str) -> zbus::Result<Option<String>> {
    let reply = connection
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "GetNameOwner",
            &(name,),
        )
        .await;
    match reply {
        Ok(reply) => reply.body().deserialize::<String>().map(Some),
        Err(problem) if unavailable(&problem) => Ok(None),
        Err(problem) => Err(problem),
    }
}

fn unavailable(problem: &zbus::Error) -> bool {
    matches!(problem, zbus::Error::MethodError(name, _, _) if matches!(
        name.as_str(),
        "org.freedesktop.DBus.Error.NameHasNoOwner"
            | "org.freedesktop.DBus.Error.ServiceUnknown"
            | "org.freedesktop.DBus.Error.AccessDenied"
            | "org.freedesktop.DBus.Error.UnknownMethod"
            | "org.freedesktop.DBus.Error.UnknownInterface"
            | "org.freedesktop.DBus.Error.UnknownObject"
    ))
}

async fn find_owner(
    connection: &zbus::Connection,
    backend: Backend,
    activate: bool,
) -> zbus::Result<Option<String>> {
    let (name, _, _) = backend.endpoint();
    let owner = service_owner(connection, name).await?;
    if owner.is_some() || !activate {
        return Ok(owner);
    }
    match connection
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "StartServiceByName",
            &(name, 0u32),
        )
        .await
    {
        Ok(_) => service_owner(connection, name).await,
        Err(problem) if unavailable(&problem) => Ok(None),
        Err(problem) => Err(problem),
    }
}

fn parse_signal(backend: Backend, message: &zbus::Message) -> Option<(u32, Signal)> {
    let header = message.header();
    let (_, path, iface) = backend.endpoint();
    if header.path()?.as_str() != path || header.interface()?.as_str() != iface {
        return None;
    }
    match (backend, header.member()?.as_str()) {
        (Backend::Desktop, "ActionInvoked") => {
            let (server, action) = message.body().deserialize::<(u32, String)>().ok()?;
            (action == "default").then_some((server, Signal::Invoked))
        }
        (Backend::Desktop, "NotificationClosed") => {
            let (server, reason) = message.body().deserialize::<(u32, u32)>().ok()?;
            Some((server, Signal::Closed(reason)))
        }
        (Backend::Desktop, "ActivationToken") => {
            let (server, token) = message.body().deserialize::<(u32, String)>().ok()?;
            Some((server, Signal::Activation(token)))
        }
        (Backend::Portal, "ActionInvoked") => {
            let (id, action, _) = message
                .body()
                .deserialize::<(String, String, Vec<Value<'_>>)>()
                .ok()?;
            let (_, server) = id.rsplit_once('-')?;
            let server = server.parse::<u32>().ok()?;
            (action == "open" && id == portal_id(server)).then_some((server, Signal::Invoked))
        }
        _ => None,
    }
}

async fn signal_stream(
    connection: &zbus::Connection,
    backend: Backend,
) -> zbus::Result<zbus::MessageStream> {
    let (_, path, interface) = backend.endpoint();
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface(interface)?
        .path(path)?
        .build();
    zbus::MessageStream::for_match_rule(rule, connection, None).await
}

fn listen(shared: &Arc<Shared>, connection: &zbus::Connection) -> zbus::Result<Arc<AtomicBool>> {
    let (desktop, portal) = run(async {
        Ok((
            signal_stream(connection, Backend::Desktop).await?,
            signal_stream(connection, Backend::Portal).await?,
        ))
    })?;
    let heard = shared.clone();
    let active = Arc::new(AtomicBool::new(true));
    let listening = active.clone();
    std::thread::Builder::new()
        .name("ardia-notification-responses".into())
        .spawn(move || {
            async_io::block_on(async {
                let mut stream = desktop.or(portal);
                while let Some(Ok(message)) = stream.next().await {
                    let response = {
                        let service = heard.service.lock();
                        if service.owner.as_deref()
                            != message.header().sender().map(|sender| sender.as_str())
                        {
                            continue;
                        }
                        let Some((server, signal)) = parse_signal(service.backend, &message) else {
                            continue;
                        };
                        heard.tracked.lock().response(server, signal)
                    };
                    if let Some(response) = response {
                        heard.answer(response);
                    }
                }
            });
            listening.store(false, Ordering::Release);
        })
        .map_err(|problem| zbus::Error::Failure(problem.to_string()))?;
    Ok(active)
}

async fn markup_capable(connection: &zbus::Connection, owner: &str) -> zbus::Result<bool> {
    let reply = connection
        .call_method(Some(owner), PATH, Some(INTERFACE), "GetCapabilities", &())
        .await?;
    let capabilities = reply.body().deserialize::<Vec<String>>()?;
    Ok(capabilities.iter().any(|c| c == "body-markup"))
}

fn adopt_service(
    shared: &Shared,
    connection: &zbus::Connection,
    backend: Backend,
    owner: String,
    capabilities: bool,
) -> Service {
    shared.adopt(backend, Some(owner.clone()));
    let needs_markup =
        capabilities && backend == Backend::Desktop && shared.service.lock().markup.is_none();
    if needs_markup && let Ok(markup) = run(markup_capable(connection, &owner)) {
        shared.service.lock().markup = Some(markup);
    }
    shared.service.lock().clone()
}

fn service_for_post(shared: &Shared, connection: &zbus::Connection) -> zbus::Result<Service> {
    let preferred = shared.service.lock().backend;
    let other = if preferred == Backend::Desktop {
        Backend::Portal
    } else {
        Backend::Desktop
    };
    for backend in [preferred, other] {
        if let Some(owner) = run(find_owner(connection, backend, true))? {
            return Ok(adopt_service(shared, connection, backend, owner, true));
        }
    }
    Err(zbus::Error::Failure(
        "no desktop notification service is available".into(),
    ))
}

fn icon_bytes(path: &std::path::Path) -> Option<Vec<u8>> {
    use std::io::Read as _;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(MAX_ICON_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (!bytes.is_empty() && bytes.len() as u64 <= MAX_ICON_BYTES).then_some(bytes)
}

fn inline_icon(bytes: &[u8]) -> Option<Value<'static>> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(1024);
    limits.max_image_height = Some(1024);
    limits.max_alloc = Some(8 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader.decode().ok()?;
    let fitted = if decoded.width() > 128 || decoded.height() > 128 {
        decoded.thumbnail(128, 128)
    } else {
        decoded
    };
    let rgba = fitted.into_rgba8();
    let (width, height) = rgba.dimensions();
    Some(Value::from(Structure::from((
        width as i32,
        height as i32,
        (width * 4) as i32,
        true,
        8i32,
        4i32,
        rgba.into_raw(),
    ))))
}

fn post_to(
    shared: &Shared,
    connection: &zbus::Connection,
    service: Service,
    note: &RichNotification,
    cancelled: &AtomicBool,
) -> zbus::Result<IconPosted> {
    let owner = service
        .owner
        .as_deref()
        .ok_or_else(|| zbus::Error::Failure("notification service disappeared".into()))?;
    let (_, path, iface) = service.backend.endpoint();
    let summary = dbus_text(&note.title, MAX_TITLE_BYTES);
    let body = shown_body(note).replace('\0', "");
    let icon = note.icon.as_deref().and_then(icon_bytes);
    let replaces = {
        let mut tracked = shared.tracked.lock();
        tracked.begin_post();
        tracked.server_of(&note.id)
    };
    let (posted, copied) = match service.backend {
        Backend::Desktop => {
            let body = if service.markup == Some(false) {
                body
            } else {
                escaped(&body)
            };
            let desktop = desktop_entry();
            let mut hints = HashMap::from([("desktop-entry", Value::from(desktop.as_str()))]);
            if note.silent {
                hints.insert("suppress-sound", Value::from(true));
            }
            let image = icon.as_deref().and_then(inline_icon);
            let copied = image.is_some();
            if let Some(image) = image {
                hints.insert("image-data", image);
            }
            let posted = run(async {
                let reply = connection
                    .call_method(
                        Some(owner),
                        path,
                        Some(iface),
                        "Notify",
                        &(
                            "Ardia",
                            replaces.unwrap_or(0),
                            desktop.as_str(),
                            summary.as_str(),
                            body.as_str(),
                            ["default", "Open"].as_slice(),
                            hints,
                            -1i32,
                        ),
                    )
                    .await?;
                reply.body().deserialize()
            });
            (posted, copied)
        }
        Backend::Portal => {
            let server = replaces.unwrap_or_else(|| NEXT_PORTAL_ID.fetch_add(1, Ordering::Relaxed));
            let id = portal_id(server);
            let mut hints = HashMap::from([
                ("title", Value::from(summary.as_str())),
                ("body", Value::from(body.as_str())),
                ("default-action", Value::from("open")),
            ]);
            if note.silent {
                hints.insert("sound", Value::from("silent"));
            }
            let copied = icon.is_some();
            if let Some(icon) = icon {
                hints.insert(
                    "icon",
                    Value::from(Structure::from(("bytes", Value::from(icon)))),
                );
            }
            let posted = run(connection.call_method(
                Some(owner),
                path,
                Some(iface),
                "AddNotification",
                &(id, hints),
            ))
            .map(|_| server);
            (posted, copied)
        }
    };
    let added = {
        let mut tracked = shared.tracked.lock();
        let added = posted.map(|server| {
            tracked.add(
                &note.id,
                server,
                note.dismissible,
                note.info.clone(),
                !cancelled.load(Ordering::Relaxed),
            )
        });
        tracked.finish_post();
        added?
    };
    if let Some(response) = added.answered {
        shared.answer(response);
    }
    for old in added.evicted {
        let _ = run(close(connection, service.backend, owner, old));
    }
    Ok(if copied {
        IconPosted::Copied
    } else if note.icon.is_some() {
        IconPosted::Rejected(None)
    } else {
        IconPosted::None
    })
}

fn show(
    shared: &Shared,
    connection: &zbus::Connection,
    note: &RichNotification,
    cancelled: &AtomicBool,
) -> zbus::Result<IconPosted> {
    let service = service_for_post(shared, connection)?;
    let backend = service.backend;
    match post_to(shared, connection, service, note, cancelled) {
        Err(problem) if backend == Backend::Desktop && unavailable(&problem) => {
            let Some(owner) = run(find_owner(connection, Backend::Portal, true))? else {
                return Err(problem);
            };
            let portal = adopt_service(shared, connection, Backend::Portal, owner, false);
            post_to(shared, connection, portal, note, cancelled)
        }
        outcome => outcome,
    }
}

fn remove(shared: &Shared, connection: &zbus::Connection, ids: &HashSet<String>) {
    let backend = shared.service.lock().backend;
    let owner = match run(find_owner(connection, backend, false)) {
        Ok(owner) => owner,
        Err(problem) => {
            log::warn!("[notifications] the desktop service isn't reachable: {problem}");
            return;
        }
    };
    shared.adopt(backend, owner.clone());
    let Some(owner) = owner else { return };
    let servers = shared.tracked.lock().servers_for(ids);
    for server in servers {
        match run(close(connection, backend, &owner, server)) {
            Ok(()) => shared.tracked.lock().forget_server(server),
            Err(problem) => log::warn!("[notifications] a notification wasn't removed: {problem}"),
        }
    }
}

fn work(shared: Arc<Shared>, jobs: Arc<JobQueue>) {
    let mut connection: Option<zbus::Connection> = None;
    let mut listener = None;
    while let Some(job) = jobs.next() {
        job.run(|job| {
            if connection.as_ref().is_some_and(zbus::Connection::is_closed) {
                connection = None;
                listener = None;
                shared.adopt(Backend::Desktop, None);
            }
            if connection.is_none() {
                connection = run(bus_of(shared.bus.as_deref()))
                    .inspect_err(|problem| {
                        log::warn!("[notifications] the session bus isn't reachable: {problem}")
                    })
                    .ok();
            }
            if let Some(connection) = &connection
                && listener
                    .as_ref()
                    .is_none_or(|listener: &Arc<AtomicBool>| !listener.load(Ordering::Acquire))
            {
                listener = listen(&shared, connection)
                    .inspect_err(|problem| {
                        log::warn!("[notifications] responses can't be heard: {problem}")
                    })
                    .ok();
            }
            match job {
                Job::Show(note, done, cancelled) => {
                    let shown = match &connection {
                        Some(connection) => show(&shared, connection, &note, &cancelled),
                        None => Err(zbus::Error::Failure("no session bus".into())),
                    };
                    if let Err(problem) = &shown {
                        log::warn!("[notifications] a notification wasn't shown: {problem}");
                    }
                    if let Some(done) = done {
                        done(PostReport {
                            failed: shown.is_err(),
                            icon: shown.unwrap_or_default(),
                            ..PostReport::default()
                        });
                    }
                }
                Job::Remove(ids) => {
                    if let Some(connection) = &connection {
                        remove(&shared, connection, &ids);
                    }
                }
            }
        });
    }
    if let Some(connection) = connection {
        let _ = run(connection.close());
    }
}

impl DesktopNotifications {
    pub(super) fn answering(responder: Option<Responder>, bus: Option<String>) -> Self {
        DesktopNotifications {
            shared: Arc::new(Shared {
                tracked: Mutex::new(Tracked::default()),
                responder,
                service: Mutex::new(Service::default()),
                bus,
            }),
            jobs: Mutex::new(None),
        }
    }

    fn send(&self, job: Job) {
        let queue = {
            let mut jobs = self.jobs.lock();
            if let Some(queue) = jobs.as_ref() {
                queue.clone()
            } else {
                let queue = Arc::new(JobQueue::default());
                let worker_queue = queue.clone();
                let shared = self.shared.clone();
                let started = crate::counted::thread_under(
                    "ardia-notifications-worker",
                    crate::counted::token(),
                    move || work(shared, worker_queue),
                );
                if let Err(problem) = started {
                    log::warn!("[notifications] notifications can't be shown: {problem}");
                    drop(jobs);
                    job.rejected();
                    return;
                }
                *jobs = Some(queue.clone());
                queue
            }
        };
        queue.push(job);
    }
}

impl Notifier for DesktopNotifications {
    fn post(&self, id: &str, title: &str, body: &str) {
        self.post_rich(&RichNotification {
            id: id.to_owned(),
            title: title.to_owned(),
            body: body.to_owned(),
            ..RichNotification::default()
        });
    }

    fn post_rich(&self, note: &RichNotification) {
        self.send(Job::Show(note.clone(), None, Arc::default()));
    }

    fn post_rich_reporting(&self, note: &RichNotification, done: PostDone) {
        self.send(Job::Show(note.clone(), Some(done), Arc::default()));
    }

    fn remove(&self, ids: &[String]) {
        let queue = self.jobs.lock().clone();
        if let Some(queue) = queue {
            queue.remove(&self.shared.tracked, ids);
        }
    }

    fn app_active(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use oo7::zbus::zvariant::OwnedValue;

    use super::*;

    fn note(id: &str) -> RichNotification {
        RichNotification {
            id: id.to_owned(),
            title: "Standup".into(),
            body: "In 5 minutes".into(),
            subtitle: Some("Calendar".into()),
            dismissible: true,
            info: vec![("tabId".into(), "7".into())],
            ..RichNotification::default()
        }
    }

    #[test]
    fn text_is_cut_on_character_boundaries_and_the_subtitle_leads_the_body() {
        assert_eq!(cut("héllo", 2), "h");
        assert_eq!(cut("abc", 10), "abc");
        assert_eq!(shown_body(&note("a")), "Calendar\nIn 5 minutes");
        let mut bare = note("b");
        bare.subtitle = None;
        assert_eq!(shown_body(&bare), "In 5 minutes");
        bare.body = "é".repeat(MAX_BODY_BYTES);
        assert!(shown_body(&bare).len() <= MAX_BODY_BYTES);
    }

    #[test]
    fn at_most_64_are_tracked_and_only_user_closes_of_dismissible_ones_answer() {
        let mut tracked = Tracked::default();
        let mut evicted = Vec::new();
        for n in 0..(MAX_TRACKED as u32 + 2) {
            evicted.extend(
                tracked
                    .add(&format!("n{n}"), n + 1, n % 2 == 0, Vec::new(), true)
                    .evicted,
            );
        }
        assert_eq!(evicted, vec![1, 2]);
        assert_eq!(tracked.server_of("n0"), None);
        assert_eq!(tracked.server_of("n2"), Some(3));
        let click = tracked.response(3, Signal::Invoked).unwrap();
        assert_eq!((click.id.as_str(), click.action.as_str()), ("n2", "click"));
        assert_eq!(tracked.response(3, Signal::Invoked), None);
        assert_eq!(tracked.response(5, Signal::Closed(1)), None);
        assert_eq!(tracked.response(6, Signal::Closed(CLOSED_BY_USER)), None);
        let closed = tracked.response(7, Signal::Closed(CLOSED_BY_USER)).unwrap();
        assert_eq!(closed.action, "close");
        assert_eq!(
            tracked.servers_for(&HashSet::from(["n8".into(), "missing".into()])),
            vec![9]
        );
        tracked.forget_server(9);
        assert_eq!(tracked.server_of("n8"), None);
    }

    type NotifyCall = (
        String,
        u32,
        String,
        String,
        String,
        Vec<String>,
        HashMap<String, OwnedValue>,
        i32,
    );

    #[test]
    fn markup_characters_are_shown_as_text() {
        assert_eq!(
            escaped("<b>hi</b> & 'x' \"y\""),
            "&lt;b&gt;hi&lt;/b&gt; &amp; &apos;x&apos; &quot;y&quot;"
        );
        assert_eq!(escaped("plain"), "plain");
        let mut tracked = Tracked::default();
        tracked.add("a", 5, true, Vec::new(), true);
        assert_eq!(tracked.response(77, Signal::Invoked), None);
        tracked.forget_all();
        assert_eq!(tracked.server_of("a"), None);
        assert!(
            tracked
                .add("b", 77, true, Vec::new(), true)
                .answered
                .is_none()
        );
    }

    #[test]
    fn a_click_heard_before_its_notification_was_recorded_still_answers() {
        let mut tracked = Tracked::default();
        assert_eq!(tracked.response(899, Signal::Invoked), None);
        tracked.begin_post();
        assert!(
            tracked
                .add("old", 899, false, Vec::new(), true)
                .answered
                .is_none()
        );
        assert_eq!(tracked.response(900, Signal::Invoked), None);
        for foreign in 0..(MAX_EARLY as u32 + 4) {
            assert_eq!(tracked.response(1000 + foreign, Signal::Closed(1)), None);
        }
        assert!(
            tracked
                .add("late", 900, false, Vec::new(), true)
                .answered
                .is_none()
        );
        assert_eq!(tracked.response(901, Signal::Invoked), None);
        let added = tracked.add("early", 901, false, vec![("k".into(), "v".into())], true);
        let answered = added.answered.expect("the early click answers");
        assert_eq!(answered.id, "early");
        assert_eq!(answered.action, "click");
        assert_eq!(tracked.server_of("early"), None);
    }

    #[derive(Debug)]
    enum Heard {
        Notify {
            summary: String,
            body: String,
            replaces: u32,
            icon: String,
            image: Option<OwnedValue>,
        },
        Close(u32),
        Portal(String),
        RemovePortal(String),
    }

    struct PrivateBus {
        daemon: std::process::Child,
        address: String,
    }

    impl PrivateBus {
        fn start() -> PrivateBus {
            use std::io::BufRead;
            let mut daemon = std::process::Command::new("dbus-daemon")
                .args(["--session", "--nofork", "--print-address=1"])
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::null())
                .spawn()
                .expect("dbus-daemon starts a private bus for this test");
            let mut address = String::new();
            std::io::BufReader::new(daemon.stdout.take().unwrap())
                .read_line(&mut address)
                .expect("the private bus prints its address");
            PrivateBus {
                daemon,
                address: address.trim().to_owned(),
            }
        }
    }

    impl Drop for PrivateBus {
        fn drop(&mut self) {
            let _ = self.daemon.kill();
            let _ = self.daemon.wait();
        }
    }

    fn fake_service(
        address: String,
        heard: mpsc::Sender<Heard>,
        ready: mpsc::Sender<()>,
    ) -> mpsc::Receiver<()> {
        fake_backend(Backend::Desktop, address, heard, ready)
    }

    fn fake_backend(
        backend: Backend,
        address: String,
        heard: mpsc::Sender<Heard>,
        ready: mpsc::Sender<()>,
    ) -> mpsc::Receiver<()> {
        let (gone, went) = mpsc::channel();
        std::thread::spawn(move || {
            async_io::block_on(async {
                let (destination, path, interface) = backend.endpoint();
                let connection = zbus::connection::Builder::address(address.as_str())?
                    .build()
                    .await?;
                let mut stream = zbus::MessageStream::from(&connection);
                connection.request_name(destination).await?;
                let _ = ready.send(());
                let mut next = 41u32;
                let mut deferred = None;
                let mut deferred_post = None;
                let mut fail_close = false;
                let mut capabilities_attempts = 0;
                let mut portal_posts = 0;
                while let Some(message) = stream.next().await {
                    let Ok(message) = message else { continue };
                    let header = message.header();
                    if header.message_type() != zbus::message::Type::MethodCall {
                        continue;
                    }
                    match header.member().map(|m| m.as_str().to_owned()).as_deref() {
                        Some("Notify") => {
                            let (_, replaces, icon, summary, body, _, mut hints, _): NotifyCall =
                                message.body().deserialize()?;
                            let hold_click = summary == "Wait for click";
                            let hold_post = summary == "Wait for post";
                            let fail = summary == "Failed post";
                            let _ = heard.send(Heard::Notify {
                                summary,
                                body,
                                replaces,
                                icon,
                                image: hints.remove("image-data"),
                            });
                            if fail {
                                connection
                                    .reply_error(
                                        &header,
                                        "org.freedesktop.Notifications.Failed",
                                        &("post failed",),
                                    )
                                    .await?;
                                continue;
                            }
                            next += 1;
                            if hold_post {
                                deferred_post = Some((message.clone(), next));
                                continue;
                            }
                            connection.reply(&header, &(next,)).await?;
                            if hold_click {
                                deferred =
                                    Some((header.sender().map(|name| name.to_owned()), next));
                                continue;
                            }
                            let action = if next == 42 { "default" } else { "other" };
                            if action == "default" {
                                connection
                                    .emit_signal(
                                        header.sender().cloned(),
                                        PATH,
                                        INTERFACE,
                                        "ActivationToken",
                                        &(next, "wayland-token"),
                                    )
                                    .await?;
                            }
                            connection
                                .emit_signal(
                                    header.sender().cloned(),
                                    PATH,
                                    INTERFACE,
                                    "ActionInvoked",
                                    &(next, action),
                                )
                                .await?;
                        }
                        Some("CloseNotification") => {
                            let (server,): (u32,) = message.body().deserialize()?;
                            let _ = heard.send(Heard::Close(server));
                            if std::mem::take(&mut fail_close) {
                                connection
                                    .reply_error(
                                        &header,
                                        "org.freedesktop.Notifications.Failed",
                                        &("close failed",),
                                    )
                                    .await?;
                            } else {
                                connection.reply(&header, &()).await?;
                            }
                        }
                        Some("GetCapabilities") => {
                            capabilities_attempts += 1;
                            if capabilities_attempts == 1 {
                                connection
                                    .reply_error(
                                        &header,
                                        "org.freedesktop.Notifications.Failed",
                                        &("capabilities failed",),
                                    )
                                    .await?;
                            } else {
                                connection.reply(&header, &(vec!["body-markup"],)).await?;
                            }
                        }
                        Some("FailNextClose") => {
                            fail_close = true;
                            connection.reply(&header, &()).await?;
                        }
                        Some("FinishPost") => {
                            if let Some((posted, server)) = deferred_post.take() {
                                let posted = posted.header();
                                connection
                                    .emit_signal(
                                        posted.sender().cloned(),
                                        PATH,
                                        INTERFACE,
                                        "ActionInvoked",
                                        &(server, "default"),
                                    )
                                    .await?;
                                connection.reply(&posted, &(server,)).await?;
                            }
                            connection.reply(&header, &()).await?;
                        }
                        Some("AddNotification") => {
                            let (id, _): (String, HashMap<String, OwnedValue>) =
                                message.body().deserialize()?;
                            let _ = heard.send(Heard::Portal(id.clone()));
                            connection.reply(&header, &()).await?;
                            portal_posts += 1;
                            if portal_posts == 2 {
                                connection
                                    .emit_signal(
                                        header.sender().cloned(),
                                        path,
                                        interface,
                                        "ActionInvoked",
                                        &(id, "open", Vec::<Value<'_>>::new()),
                                    )
                                    .await?;
                            }
                        }
                        Some("RemoveNotification") => {
                            let (id,): (String,) = message.body().deserialize()?;
                            let _ = heard.send(Heard::RemovePortal(id));
                            connection.reply(&header, &()).await?;
                        }
                        Some("ClickDeferred") => {
                            if let Some((recipient, server)) = deferred.take() {
                                let _ = connection
                                    .emit_signal(
                                        recipient,
                                        PATH,
                                        INTERFACE,
                                        "ActionInvoked",
                                        &(server, "default"),
                                    )
                                    .await;
                            }
                            connection.reply(&header, &()).await?;
                        }
                        Some("Quit") => {
                            connection.release_name(destination).await?;
                            connection.reply(&header, &()).await?;
                            break;
                        }
                        _ => {}
                    }
                }
                zbus::Result::Ok(())
            })
            .expect("the fake notification service runs");
            let _ = gone.send(());
        });
        went
    }

    fn call_fake_service(address: &str, method: &str) {
        run(async {
            let connection = zbus::connection::Builder::address(address)?.build().await?;
            connection
                .call_method(Some(DESTINATION), PATH, Some(INTERFACE), method, &())
                .await?;
            zbus::Result::Ok(())
        })
        .expect("the fake service answers");
    }

    #[test]
    fn a_restarted_service_that_reuses_an_id_answers_the_new_notification() {
        let bus = PrivateBus::start();
        let wait = std::time::Duration::from_secs(10);
        let (heard, hearing) = mpsc::channel();
        let (ready, readied) = mpsc::channel();
        let first = fake_service(bus.address.clone(), heard.clone(), ready.clone());
        readied
            .recv_timeout(wait)
            .expect("the first service starts");
        let (clicked, clicks) = mpsc::channel();
        let clicked = parking_lot::Mutex::new(clicked);
        let notifier = DesktopNotifications::answering(
            Some(Arc::new(move |response| {
                let _ = clicked.lock().send(response);
            })),
            Some(bus.address.clone()),
        );
        let mut before = note("before");
        before.title = "Wait for click".into();
        let (posted, posts) = mpsc::channel();
        notifier.post_rich_reporting(
            &before,
            Box::new(move |report| posted.send(report).unwrap()),
        );
        assert!(matches!(
            hearing.recv_timeout(wait).unwrap(),
            Heard::Notify { .. }
        ));
        assert!(!posts.recv_timeout(wait).unwrap().failed);
        assert_eq!(notifier.shared.tracked.lock().server_of("before"), Some(42));
        call_fake_service(&bus.address, "Quit");
        first
            .recv_timeout(wait)
            .expect("the first service leaves the bus");
        let _second = fake_service(bus.address.clone(), heard, ready);
        readied
            .recv_timeout(wait)
            .expect("the restarted service starts");
        notifier.post_rich(&note("after"));
        assert!(matches!(
            hearing.recv_timeout(wait).unwrap(),
            Heard::Notify { replaces: 0, .. }
        ));
        let click = clicks
            .recv_timeout(wait)
            .expect("the restarted service's click comes back");
        assert_eq!(click.id, "after");
        assert_eq!(notifier.shared.tracked.lock().server_of("before"), None);
        assert!(
            clicks
                .recv_timeout(std::time::Duration::from_millis(300))
                .is_err()
        );
    }

    #[test]
    fn a_full_queue_fails_a_post_and_accepts_another_when_drained() {
        let queue = Arc::new(JobQueue::default());
        let notifier = DesktopNotifications::default();
        *notifier.jobs.lock() = Some(queue.clone());
        for id in 0..MAX_PENDING {
            notifier.post_rich(&note(&id.to_string()));
        }

        let (posted, posts) = mpsc::channel();
        notifier.post_rich_reporting(
            &note("overflow"),
            Box::new(move |report| posted.send(report).unwrap()),
        );
        assert!(posts.try_recv().unwrap().failed);
        assert!(matches!(
            queue.next().unwrap().into_inner(),
            Job::Show(note, _, _) if note.id == "0"
        ));
        notifier.post_rich(&note("accepted"));
        assert!(matches!(
            queue.pending.lock().posts.back().unwrap().get(),
            Job::Show(note, _, _) if note.id == "accepted"
        ));
    }

    #[test]
    fn closing_notices_takes_priority_over_a_full_post_queue() {
        let queue = Arc::new(JobQueue::default());
        let notifier = DesktopNotifications::default();
        *notifier.jobs.lock() = Some(queue.clone());
        notifier
            .shared
            .tracked
            .lock()
            .add("shown", 41, true, Vec::new(), true);
        notifier.post_rich(&note("posting"));
        assert!(matches!(
            queue.next().unwrap().into_inner(),
            Job::Show(note, _, _) if note.id == "posting"
        ));
        for id in 0..MAX_PENDING {
            notifier.post_rich(&note(&id.to_string()));
        }

        notifier.remove(&[
            "shown".into(),
            "posting".into(),
            "0".into(),
            "missing".into(),
        ]);
        notifier.post_rich(&note("shown"));

        assert!(matches!(
            queue.next().unwrap().into_inner(),
            Job::Remove(ids) if ids == HashSet::from(["shown".into(), "posting".into()])
        ));
        assert!(matches!(
            queue.next().unwrap().into_inner(),
            Job::Show(note, _, _) if note.id == "1"
        ));
        assert!(matches!(
            queue.pending.lock().posts.back().unwrap().get(),
            Job::Show(note, _, _) if note.id == "shown"
        ));
    }

    #[test]
    fn a_failed_post_keeps_earlier_notifications_clickable() {
        let bus = PrivateBus::start();
        let wait = Duration::from_secs(10);
        let (heard, hearing) = mpsc::channel();
        let (ready, readied) = mpsc::channel();
        fake_service(bus.address.clone(), heard, ready);
        readied.recv_timeout(wait).unwrap();
        let (clicked, clicks) = mpsc::channel();
        let notifier = DesktopNotifications::answering(
            Some(Arc::new(move |response| {
                let _ = clicked.send(response);
            })),
            Some(bus.address.clone()),
        );

        let mut earlier = note("earlier");
        earlier.title = "Wait for click".into();
        let (posted, posts) = mpsc::channel();
        notifier.post_rich_reporting(
            &earlier,
            Box::new(move |report| posted.send(report).unwrap()),
        );
        assert!(matches!(
            hearing.recv_timeout(wait).unwrap(),
            Heard::Notify { .. }
        ));
        assert!(!posts.recv_timeout(wait).unwrap().failed);

        let mut later = note("later");
        later.title = "Failed post".into();
        let (posted, posts) = mpsc::channel();
        notifier.post_rich_reporting(&later, Box::new(move |report| posted.send(report).unwrap()));
        assert!(matches!(
            hearing.recv_timeout(wait).unwrap(),
            Heard::Notify { .. }
        ));
        assert!(posts.recv_timeout(wait).unwrap().failed);

        call_fake_service(&bus.address, "ClickDeferred");
        assert_eq!(
            clicks
                .recv_timeout(wait)
                .expect("the first click comes back")
                .id,
            "earlier"
        );
    }

    #[test]
    fn notifications_reach_the_desktop_service_and_clicks_come_back() {
        let bus = PrivateBus::start();
        let (heard, hearing) = mpsc::channel();
        let (ready, readied) = mpsc::channel();
        fake_service(bus.address.clone(), heard, ready);
        readied
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the fake service owns org.freedesktop.Notifications");
        let (clicked, clicks) = mpsc::channel();
        let clicked = parking_lot::Mutex::new(clicked);
        let notifier = DesktopNotifications::answering(
            Some(Arc::new(move |response| {
                let _ = clicked.lock().send(response);
            })),
            Some(bus.address.clone()),
        );
        let icon_file = tempfile::NamedTempFile::new().unwrap();
        image::RgbaImage::new(4, 5)
            .save_with_format(icon_file.path(), image::ImageFormat::Png)
            .unwrap();
        let mut meeting = note("meeting");
        meeting.title = "Stand\0up".into();
        meeting.body = "In 5\0 minutes".into();
        meeting.icon = Some(icon_file.path().to_owned());
        let (posted, posts) = mpsc::channel();
        notifier.post_rich_reporting(
            &meeting,
            Box::new(move |report| posted.send(report).unwrap()),
        );
        let wait = std::time::Duration::from_secs(10);
        match hearing.recv_timeout(wait).unwrap() {
            Heard::Notify {
                summary,
                body,
                replaces,
                icon,
                image,
            } => {
                assert_eq!(summary, "Standup");
                assert_eq!(body, "Calendar\nIn 5 minutes");
                assert_eq!(replaces, 0);
                assert_eq!(icon, desktop_entry());
                let image = image.as_ref().unwrap();
                let fields = <&Structure<'_>>::try_from(image).unwrap().fields();
                assert_eq!(i32::try_from(&fields[0]).unwrap(), 4);
                assert_eq!(i32::try_from(&fields[1]).unwrap(), 5);
                assert_eq!(i32::try_from(&fields[2]).unwrap(), 16);
            }
            other => panic!("expected a notification, got {other:?}"),
        }
        let report = posts.recv_timeout(wait).expect("the post reports its icon");
        assert!(!report.failed);
        assert_eq!(report.icon, IconPosted::Copied);
        let click = clicks.recv_timeout(wait).expect("the click comes back");
        assert_eq!(click.id, "meeting");
        assert_eq!(click.action, "click");
        assert_eq!(click.activation_token.as_deref(), Some("wayland-token"));
        assert_eq!(click.info, vec![("tabId".to_owned(), "7".to_owned())]);
        notifier.post_rich(&note("kept"));
        assert!(matches!(
            hearing.recv_timeout(wait).unwrap(),
            Heard::Notify { .. }
        ));
        notifier.remove(&["kept".to_owned()]);
        assert!(matches!(
            hearing.recv_timeout(wait).unwrap(),
            Heard::Close(43)
        ));
        assert!(clicks.try_recv().is_err());
    }

    #[test]
    fn a_removed_inflight_post_cannot_answer_and_a_failed_close_retries() {
        let bus = PrivateBus::start();
        let (heard, hearing) = mpsc::channel();
        let (ready, readied) = mpsc::channel();
        fake_service(bus.address.clone(), heard, ready);
        let wait = Duration::from_secs(10);
        readied.recv_timeout(wait).unwrap();
        let (clicked, clicks) = mpsc::channel();
        let notifier = DesktopNotifications::answering(
            Some(Arc::new(move |response| {
                let _ = clicked.send(response);
            })),
            Some(bus.address.clone()),
        );
        call_fake_service(&bus.address, "FailNextClose");
        let mut offered = note("inflight");
        offered.title = "Wait for post".into();
        notifier.post_rich(&offered);
        assert!(matches!(
            hearing.recv_timeout(wait).unwrap(),
            Heard::Notify { .. }
        ));
        let ids = ["inflight".to_owned()];
        notifier.remove(&ids);
        call_fake_service(&bus.address, "FinishPost");
        assert!(matches!(
            hearing.recv_timeout(wait).unwrap(),
            Heard::Close(42)
        ));
        assert_eq!(
            notifier.shared.tracked.lock().server_of("inflight"),
            Some(42)
        );
        notifier.remove(&ids);
        assert!(matches!(
            hearing.recv_timeout(wait).unwrap(),
            Heard::Close(42)
        ));
        assert!(clicks.recv_timeout(Duration::from_millis(200)).is_err());
    }

    #[test]
    fn markup_lookup_retries_and_a_dead_listener_can_be_replaced() {
        let bus = PrivateBus::start();
        let (heard, _) = mpsc::channel();
        let (ready, readied) = mpsc::channel();
        fake_service(bus.address.clone(), heard, ready);
        readied.recv_timeout(CALL_WAIT).unwrap();
        let notifier = DesktopNotifications::answering(None, Some(bus.address.clone()));
        let connection = run(bus_of(Some(&bus.address))).unwrap();
        let owner = run(find_owner(&connection, Backend::Desktop, false))
            .unwrap()
            .unwrap();
        assert_eq!(
            adopt_service(
                &notifier.shared,
                &connection,
                Backend::Desktop,
                owner.clone(),
                true
            )
            .markup,
            None
        );
        assert_eq!(
            adopt_service(&notifier.shared, &connection, Backend::Desktop, owner, true).markup,
            Some(true)
        );

        let listening = listen(&notifier.shared, &connection).unwrap();
        run(connection.close()).unwrap();
        let end = Instant::now() + CALL_WAIT;
        while listening.load(Ordering::Acquire) {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(10));
        }
        let connection = run(bus_of(Some(&bus.address))).unwrap();
        assert!(
            listen(&notifier.shared, &connection)
                .unwrap()
                .load(Ordering::Acquire)
        );
        run(connection.close()).unwrap();
    }

    #[test]
    fn the_portal_delivers_removals_replacements_and_clicks_without_a_desktop_daemon() {
        let bus = PrivateBus::start();
        let (heard, hearing) = mpsc::channel();
        let (ready, readied) = mpsc::channel();
        fake_backend(Backend::Portal, bus.address.clone(), heard, ready);
        let wait = Duration::from_secs(10);
        readied.recv_timeout(wait).unwrap();
        let (clicked, clicks) = mpsc::channel();
        let notifier = DesktopNotifications::answering(
            Some(Arc::new(move |response| {
                let _ = clicked.send(response);
            })),
            Some(bus.address.clone()),
        );
        notifier.post_rich(&note("portal"));
        let Heard::Portal(first) = hearing.recv_timeout(wait).unwrap() else {
            panic!("portal post expected")
        };
        notifier.post_rich(&note("portal"));
        let Heard::Portal(replaced) = hearing.recv_timeout(wait).unwrap() else {
            panic!("portal post expected")
        };
        assert_eq!(first, replaced);
        assert_eq!(clicks.recv_timeout(wait).unwrap().id, "portal");
        notifier.post_rich(&note("portal-close"));
        let Heard::Portal(closed) = hearing.recv_timeout(wait).unwrap() else {
            panic!("portal post expected")
        };
        notifier.remove(&["portal-close".into()]);
        assert!(
            matches!(hearing.recv_timeout(wait).unwrap(), Heard::RemovePortal(id) if id == closed)
        );
    }
}
